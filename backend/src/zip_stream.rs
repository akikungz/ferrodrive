use std::path::{Path, PathBuf};

use chrono::{DateTime, Datelike, Timelike, Utc};
use crc32fast::Hasher as Crc32;
use flate2::{Compress, Compression, FlushCompress, Status};
use tokio::io::{AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::security::path::is_symlink_within_root;

const UTF8_AND_DATA_DESCRIPTOR_FLAG: u16 = 0x0808;
const UTF8_ONLY_FLAG: u16 = 0x0800;
const ZIP64_LIMIT: u64 = 0xFFFF_FFFF;
const ZIP64_EXTRA_ID: u16 = 0x0001;
const VERSION_ZIP20: u16 = 20;
const VERSION_ZIP64: u16 = 45;

struct CentralDirEntry {
    name: Vec<u8>,
    method: u16,
    flags: u16,
    mod_time: u16,
    mod_date: u16,
    crc32: u32,
    compressed_size: u64,
    uncompressed_size: u64,
    local_header_offset: u64,
    external_attr: u32,
    is_zip64: bool,
}

fn system_time_to_dos(time: std::io::Result<std::time::SystemTime>) -> (u16, u16) {
    let Ok(st) = time else {
        return (0, 0x0021);
    };
    let dt: DateTime<Utc> = st.into();
    let year = dt.year().clamp(1980, 2107);
    let month = dt.month();
    let day = dt.day();
    let hour = dt.hour();
    let minute = dt.minute();
    let second = dt.second();

    let dos_time = ((hour as u16) << 11) | ((minute as u16) << 5) | ((second / 2) as u16);
    let dos_date = (((year - 1980) as u16) << 9) | ((month as u16) << 5) | (day as u16);
    (dos_time, dos_date)
}

#[derive(Debug, Clone)]
pub struct ZipSourceItem {
    pub fs_path: PathBuf,
    pub guard_root: PathBuf,
    pub zip_name: String,
    pub is_dir: bool,
}

/// Streams a valid UTF-8 ZIP archive directly into `writer` with constant memory per file.
/// Uses Data Descriptors (flag bit 3) so files do not need to be buffered in memory or read twice.
/// Automatically upgrades to ZIP64 headers/descriptors when sizes, offsets, or entry counts exceed 32-bit/16-bit limits.
pub async fn write_zip_stream<W: AsyncWrite + Unpin>(
    writer: &mut W,
    sources: Vec<ZipSourceItem>,
) -> std::io::Result<()> {
    write_zip_stream_with_options(writer, sources, false).await
}

async fn write_zip_stream_with_options<W: AsyncWrite + Unpin>(
    writer: &mut W,
    sources: Vec<ZipSourceItem>,
    force_zip64: bool,
) -> std::io::Result<()> {
    let mut offset: u64 = 0;
    let mut entries: Vec<CentralDirEntry> = Vec::new();

    for source in sources {
        if source.is_dir {
            write_directory_recursive(
                writer,
                &source.guard_root,
                &source.fs_path,
                &source.zip_name,
                &mut offset,
                &mut entries,
                force_zip64,
            )
            .await?;
        } else {
            let sym_meta = match tokio::fs::symlink_metadata(&source.fs_path).await {
                Ok(m) => m,
                Err(_) => continue,
            };
            if sym_meta.file_type().is_symlink()
                && !is_symlink_within_root(&source.guard_root, &source.fs_path)
            {
                continue;
            }
            write_file_entry(
                writer,
                &source.fs_path,
                &source.zip_name,
                &mut offset,
                &mut entries,
                force_zip64,
            )
            .await?;
        }
    }

    // Write Central Directory
    let cd_start = offset;
    let mut any_entry_zip64 = false;
    for entry in &entries {
        let need_uncomp64 = entry.uncompressed_size >= ZIP64_LIMIT || entry.is_zip64;
        let need_comp64 = entry.compressed_size >= ZIP64_LIMIT || entry.is_zip64;
        let need_offset64 = entry.local_header_offset >= ZIP64_LIMIT;
        let entry_needs_zip64 = need_uncomp64 || need_comp64 || need_offset64;
        if entry_needs_zip64 {
            any_entry_zip64 = true;
        }

        let mut extra = Vec::new();
        if entry_needs_zip64 {
            let mut payload = Vec::with_capacity(24);
            if need_uncomp64 {
                payload.extend_from_slice(&entry.uncompressed_size.to_le_bytes());
            }
            if need_comp64 {
                payload.extend_from_slice(&entry.compressed_size.to_le_bytes());
            }
            if need_offset64 {
                payload.extend_from_slice(&entry.local_header_offset.to_le_bytes());
            }
            extra.extend_from_slice(&ZIP64_EXTRA_ID.to_le_bytes());
            extra.extend_from_slice(&(payload.len() as u16).to_le_bytes());
            extra.extend_from_slice(&payload);
        }

        let version = if entry_needs_zip64 {
            VERSION_ZIP64
        } else {
            VERSION_ZIP20
        };
        let comp32 = if need_comp64 {
            ZIP64_LIMIT as u32
        } else {
            entry.compressed_size as u32
        };
        let uncomp32 = if need_uncomp64 {
            ZIP64_LIMIT as u32
        } else {
            entry.uncompressed_size as u32
        };
        let offset32 = if need_offset64 {
            ZIP64_LIMIT as u32
        } else {
            entry.local_header_offset as u32
        };

        let mut hdr = Vec::with_capacity(46 + entry.name.len() + extra.len());
        hdr.extend_from_slice(&0x0201_4b50u32.to_le_bytes()); // signature
        hdr.extend_from_slice(&version.to_le_bytes()); // version made by
        hdr.extend_from_slice(&version.to_le_bytes()); // version needed
        hdr.extend_from_slice(&entry.flags.to_le_bytes());
        hdr.extend_from_slice(&entry.method.to_le_bytes());
        hdr.extend_from_slice(&entry.mod_time.to_le_bytes());
        hdr.extend_from_slice(&entry.mod_date.to_le_bytes());
        hdr.extend_from_slice(&entry.crc32.to_le_bytes());
        hdr.extend_from_slice(&comp32.to_le_bytes());
        hdr.extend_from_slice(&uncomp32.to_le_bytes());
        hdr.extend_from_slice(&(entry.name.len() as u16).to_le_bytes());
        hdr.extend_from_slice(&(extra.len() as u16).to_le_bytes());
        hdr.extend_from_slice(&0u16.to_le_bytes()); // comment len
        hdr.extend_from_slice(&0u16.to_le_bytes()); // disk number start
        hdr.extend_from_slice(&0u16.to_le_bytes()); // internal file attr
        hdr.extend_from_slice(&entry.external_attr.to_le_bytes());
        hdr.extend_from_slice(&offset32.to_le_bytes());
        hdr.extend_from_slice(&entry.name);
        hdr.extend_from_slice(&extra);
        writer.write_all(&hdr).await?;
        offset += hdr.len() as u64;
    }

    let cd_size = offset - cd_start;
    let needs_zip64_eocd = force_zip64
        || any_entry_zip64
        || entries.len() >= 0xFFFF
        || cd_size >= ZIP64_LIMIT
        || cd_start >= ZIP64_LIMIT;

    if needs_zip64_eocd {
        let zip64_eocd_start = offset;
        let mut eocd64 = Vec::with_capacity(56);
        eocd64.extend_from_slice(&0x0606_4b50u32.to_le_bytes()); // signature
        eocd64.extend_from_slice(&44u64.to_le_bytes()); // size of remaining record
        eocd64.extend_from_slice(&VERSION_ZIP64.to_le_bytes()); // version made by
        eocd64.extend_from_slice(&VERSION_ZIP64.to_le_bytes()); // version needed
        eocd64.extend_from_slice(&0u32.to_le_bytes()); // disk number
        eocd64.extend_from_slice(&0u32.to_le_bytes()); // disk with CD
        eocd64.extend_from_slice(&(entries.len() as u64).to_le_bytes());
        eocd64.extend_from_slice(&(entries.len() as u64).to_le_bytes());
        eocd64.extend_from_slice(&cd_size.to_le_bytes());
        eocd64.extend_from_slice(&cd_start.to_le_bytes());
        writer.write_all(&eocd64).await?;

        let mut locator = Vec::with_capacity(20);
        locator.extend_from_slice(&0x0706_4b50u32.to_le_bytes()); // signature
        locator.extend_from_slice(&0u32.to_le_bytes()); // disk with ZIP64 EOCD
        locator.extend_from_slice(&zip64_eocd_start.to_le_bytes());
        locator.extend_from_slice(&1u32.to_le_bytes()); // total disks
        writer.write_all(&locator).await?;
    }

    let entries16 = if entries.len() >= 0xFFFF {
        0xFFFFu16
    } else {
        entries.len() as u16
    };
    let cd_size32 = cd_size.min(ZIP64_LIMIT) as u32;
    let cd_start32 = cd_start.min(ZIP64_LIMIT) as u32;

    let mut eocd = Vec::with_capacity(22);
    eocd.extend_from_slice(&0x0605_4b50u32.to_le_bytes()); // signature
    eocd.extend_from_slice(&0u16.to_le_bytes()); // disk number
    eocd.extend_from_slice(&0u16.to_le_bytes()); // disk with CD
    eocd.extend_from_slice(&entries16.to_le_bytes());
    eocd.extend_from_slice(&entries16.to_le_bytes());
    eocd.extend_from_slice(&cd_size32.to_le_bytes());
    eocd.extend_from_slice(&cd_start32.to_le_bytes());
    eocd.extend_from_slice(&0u16.to_le_bytes()); // comment len
    writer.write_all(&eocd).await?;
    writer.flush().await?;
    Ok(())
}

async fn write_directory_recursive<W: AsyncWrite + Unpin>(
    writer: &mut W,
    root_canon: &Path,
    dir_path: &Path,
    zip_prefix: &str,
    offset: &mut u64,
    entries: &mut Vec<CentralDirEntry>,
    force_zip64: bool,
) -> std::io::Result<()> {
    // Iterative stack avoids recursive async boxing
    let mut stack: Vec<(PathBuf, String)> = vec![(dir_path.to_path_buf(), zip_prefix.to_string())];

    while let Some((cur_dir, cur_prefix)) = stack.pop() {
        let dir_zip_name = if cur_prefix.ends_with('/') {
            cur_prefix.clone()
        } else {
            format!("{cur_prefix}/")
        };
        if !dir_zip_name.is_empty() && dir_zip_name != "/" {
            let (mod_time, mod_date) = tokio::fs::metadata(&cur_dir)
                .await
                .map(|m| system_time_to_dos(m.modified()))
                .unwrap_or((0, 0x0021));
            write_dir_entry(writer, &dir_zip_name, mod_time, mod_date, offset, entries).await?;
        }

        let mut rd = match tokio::fs::read_dir(&cur_dir).await {
            Ok(rd) => rd,
            Err(_) => continue,
        };

        while let Some(entry) = rd.next_entry().await? {
            let entry_path = entry.path();
            let file_name = entry.file_name().to_string_lossy().to_string();
            let sym_meta = match tokio::fs::symlink_metadata(&entry_path).await {
                Ok(m) => m,
                Err(_) => continue,
            };

            let target_meta = if sym_meta.file_type().is_symlink() {
                if !is_symlink_within_root(root_canon, &entry_path) {
                    continue;
                }
                match tokio::fs::metadata(&entry_path).await {
                    Ok(m) => m,
                    Err(_) => continue,
                }
            } else {
                sym_meta
            };

            let child_zip_name = if cur_prefix.is_empty() {
                file_name
            } else {
                format!("{}/{file_name}", cur_prefix.trim_end_matches('/'))
            };

            if target_meta.is_dir() {
                // Don't recurse infinitely on symlinks to directories
                if !entry
                    .file_type()
                    .await
                    .map(|t| t.is_symlink())
                    .unwrap_or(false)
                {
                    stack.push((entry_path, child_zip_name));
                }
            } else if target_meta.is_file() {
                write_file_entry(
                    writer,
                    &entry_path,
                    &child_zip_name,
                    offset,
                    entries,
                    force_zip64,
                )
                .await?;
            }
        }
    }

    Ok(())
}

async fn write_dir_entry<W: AsyncWrite + Unpin>(
    writer: &mut W,
    zip_name: &str,
    mod_time: u16,
    mod_date: u16,
    offset: &mut u64,
    entries: &mut Vec<CentralDirEntry>,
) -> std::io::Result<()> {
    let name_bytes = zip_name.as_bytes().to_vec();
    let local_offset = *offset;

    let mut hdr = Vec::with_capacity(30 + name_bytes.len());
    hdr.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
    hdr.extend_from_slice(&VERSION_ZIP20.to_le_bytes());
    hdr.extend_from_slice(&UTF8_ONLY_FLAG.to_le_bytes());
    hdr.extend_from_slice(&0u16.to_le_bytes()); // store
    hdr.extend_from_slice(&mod_time.to_le_bytes());
    hdr.extend_from_slice(&mod_date.to_le_bytes());
    hdr.extend_from_slice(&0u32.to_le_bytes()); // crc
    hdr.extend_from_slice(&0u32.to_le_bytes()); // comp
    hdr.extend_from_slice(&0u32.to_le_bytes()); // uncomp
    hdr.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
    hdr.extend_from_slice(&0u16.to_le_bytes()); // extra len
    hdr.extend_from_slice(&name_bytes);
    writer.write_all(&hdr).await?;
    *offset += hdr.len() as u64;

    entries.push(CentralDirEntry {
        name: name_bytes,
        method: 0,
        flags: UTF8_ONLY_FLAG,
        mod_time,
        mod_date,
        crc32: 0,
        compressed_size: 0,
        uncompressed_size: 0,
        local_header_offset: local_offset,
        external_attr: 0x10,
        is_zip64: false,
    });
    Ok(())
}

fn should_store_uncompressed(name: &str) -> bool {
    let ext = Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_lowercase())
        .unwrap_or_default();
    matches!(
        ext.as_str(),
        "jpg"
            | "jpeg"
            | "png"
            | "webp"
            | "gif"
            | "avif"
            | "mp4"
            | "mkv"
            | "webm"
            | "mov"
            | "avi"
            | "mp3"
            | "m4a"
            | "aac"
            | "ogg"
            | "flac"
            | "opus"
            | "zip"
            | "gz"
            | "tar"
            | "bz2"
            | "xz"
            | "7z"
            | "rar"
            | "zst"
            | "pdf"
            | "woff"
            | "woff2"
    )
}

async fn write_file_entry<W: AsyncWrite + Unpin>(
    writer: &mut W,
    fs_path: &Path,
    zip_name: &str,
    offset: &mut u64,
    entries: &mut Vec<CentralDirEntry>,
    force_zip64: bool,
) -> std::io::Result<()> {
    let meta = tokio::fs::metadata(fs_path).await?;
    let expected_size = meta.len();
    let (mod_time, mod_date) = system_time_to_dos(meta.modified());

    let name_bytes = zip_name.as_bytes().to_vec();
    let method: u16 = if should_store_uncompressed(zip_name) {
        0
    } else {
        8
    };
    let local_offset = *offset;
    // Include 64 MiB safety headroom below 4 GiB so incompressible DEFLATE expansion or slight file
    // growth still emits a ZIP64 Local File Header matching the 24-byte ZIP64 Data Descriptor.
    const ZIP64_PRE_STREAM_THRESHOLD: u64 = ZIP64_LIMIT.saturating_sub(64 * 1024 * 1024);
    let use_zip64 =
        force_zip64 || expected_size >= ZIP64_PRE_STREAM_THRESHOLD || local_offset >= ZIP64_LIMIT;
    let version = if use_zip64 {
        VERSION_ZIP64
    } else {
        VERSION_ZIP20
    };
    let size_placeholder: u32 = if use_zip64 { ZIP64_LIMIT as u32 } else { 0 };
    let extra_len: u16 = if use_zip64 { 20 } else { 0 };

    // Local File Header with Data Descriptor flag
    let mut hdr = Vec::with_capacity(30 + name_bytes.len() + extra_len as usize);
    hdr.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
    hdr.extend_from_slice(&version.to_le_bytes());
    hdr.extend_from_slice(&UTF8_AND_DATA_DESCRIPTOR_FLAG.to_le_bytes());
    hdr.extend_from_slice(&method.to_le_bytes());
    hdr.extend_from_slice(&mod_time.to_le_bytes());
    hdr.extend_from_slice(&mod_date.to_le_bytes());
    hdr.extend_from_slice(&0u32.to_le_bytes()); // crc placeholder
    hdr.extend_from_slice(&size_placeholder.to_le_bytes()); // comp size placeholder
    hdr.extend_from_slice(&size_placeholder.to_le_bytes()); // uncomp size placeholder
    hdr.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
    hdr.extend_from_slice(&extra_len.to_le_bytes());
    hdr.extend_from_slice(&name_bytes);
    if use_zip64 {
        hdr.extend_from_slice(&ZIP64_EXTRA_ID.to_le_bytes());
        hdr.extend_from_slice(&16u16.to_le_bytes());
        hdr.extend_from_slice(&0u64.to_le_bytes()); // uncompressed size placeholder
        hdr.extend_from_slice(&0u64.to_le_bytes()); // compressed size placeholder
    }
    writer.write_all(&hdr).await?;
    *offset += hdr.len() as u64;

    let mut file = tokio::fs::File::open(fs_path).await?;
    let mut hasher = Crc32::new();
    let mut in_buf = vec![0u8; 64 * 1024];
    let mut uncompressed_size: u64 = 0;
    let mut compressed_size: u64 = 0;

    if method == 0 {
        loop {
            let n = file.read(&mut in_buf).await?;
            if n == 0 {
                break;
            }
            hasher.update(&in_buf[..n]);
            writer.write_all(&in_buf[..n]).await?;
            uncompressed_size += n as u64;
            compressed_size += n as u64;
        }
    } else {
        let mut compressor = Compress::new(Compression::fast(), false);
        let mut out_buf = vec![0u8; 64 * 1024];

        loop {
            let n = file.read(&mut in_buf).await?;
            if n == 0 {
                break;
            }
            hasher.update(&in_buf[..n]);
            uncompressed_size += n as u64;

            let mut consumed = 0;
            while consumed < n {
                let before_in = compressor.total_in();
                let before_out = compressor.total_out();
                let _ = compressor
                    .compress(&in_buf[consumed..n], &mut out_buf, FlushCompress::None)
                    .map_err(|e| std::io::Error::other(format!("deflate error: {e}")))?;
                let delta_in = (compressor.total_in() - before_in) as usize;
                let delta_out = (compressor.total_out() - before_out) as usize;
                consumed += delta_in;
                if delta_out > 0 {
                    writer.write_all(&out_buf[..delta_out]).await?;
                    compressed_size += delta_out as u64;
                }
            }
        }

        // Finish deflate stream
        loop {
            let before_out = compressor.total_out();
            let status = compressor
                .compress(&[], &mut out_buf, FlushCompress::Finish)
                .map_err(|e| std::io::Error::other(format!("deflate finish error: {e}")))?;
            let delta_out = (compressor.total_out() - before_out) as usize;
            if delta_out > 0 {
                writer.write_all(&out_buf[..delta_out]).await?;
                compressed_size += delta_out as u64;
            }
            if status == Status::StreamEnd {
                break;
            }
        }
    }

    *offset += compressed_size;
    let crc = hasher.finalize();
    let entry_zip64 =
        use_zip64 || compressed_size >= ZIP64_LIMIT || uncompressed_size >= ZIP64_LIMIT;

    if entry_zip64 {
        // Write 24-byte ZIP64 Data Descriptor
        let mut dd = Vec::with_capacity(24);
        dd.extend_from_slice(&0x0807_4b50u32.to_le_bytes());
        dd.extend_from_slice(&crc.to_le_bytes());
        dd.extend_from_slice(&compressed_size.to_le_bytes());
        dd.extend_from_slice(&uncompressed_size.to_le_bytes());
        writer.write_all(&dd).await?;
        *offset += 24;
    } else {
        // Write 16-byte classic Data Descriptor
        let mut dd = Vec::with_capacity(16);
        dd.extend_from_slice(&0x0807_4b50u32.to_le_bytes());
        dd.extend_from_slice(&crc.to_le_bytes());
        dd.extend_from_slice(&(compressed_size as u32).to_le_bytes());
        dd.extend_from_slice(&(uncompressed_size as u32).to_le_bytes());
        writer.write_all(&dd).await?;
        *offset += 16;
    }

    entries.push(CentralDirEntry {
        name: name_bytes,
        method,
        flags: UTF8_AND_DATA_DESCRIPTOR_FLAG,
        mod_time,
        mod_date,
        crc32: crc,
        compressed_size,
        uncompressed_size,
        local_header_offset: local_offset,
        external_attr: 0,
        is_zip64: entry_zip64,
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_zip_stream_valid_headers_and_data() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("folder");
        std::fs::create_dir_all(&dir).unwrap();
        let txt_path = dir.join("hello.txt");
        let bin_path = tmp.path().join("photo.png");
        std::fs::write(&txt_path, b"hello world hello world hello world!").unwrap();
        std::fs::write(&bin_path, vec![0x89, b'P', b'N', b'G', 1, 2, 3, 4]).unwrap();

        let mut buf = Vec::new();
        let guard_root = std::fs::canonicalize(tmp.path()).unwrap();
        write_zip_stream(
            &mut buf,
            vec![
                ZipSourceItem {
                    fs_path: dir,
                    guard_root: guard_root.clone(),
                    zip_name: "folder".to_string(),
                    is_dir: true,
                },
                ZipSourceItem {
                    fs_path: bin_path,
                    guard_root,
                    zip_name: "photo.png".to_string(),
                    is_dir: false,
                },
            ],
        )
        .await
        .unwrap();

        // Starts with Local File Header PK\x03\x04
        assert_eq!(&buf[0..4], &[0x50, 0x4b, 0x03, 0x04]);
        // Ends with EOCD signature at len - 22
        let eocd_pos = buf.len() - 22;
        assert_eq!(&buf[eocd_pos..eocd_pos + 4], &[0x50, 0x4b, 0x05, 0x06]);
        // Entry count should be 3 (folder/, folder/hello.txt, photo.png)
        let entry_count = u16::from_le_bytes([buf[eocd_pos + 10], buf[eocd_pos + 11]]);
        assert_eq!(entry_count, 3);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn test_zip_stream_excludes_cross_user_symlink() {
        let tmp = tempfile::tempdir().unwrap();
        let user_a = tmp.path().join("alice");
        let user_b = tmp.path().join("bob");
        let dir_a = user_a.join("docs");
        std::fs::create_dir_all(&dir_a).unwrap();
        std::fs::create_dir_all(&user_b).unwrap();

        std::fs::write(dir_a.join("ok.txt"), b"alice data").unwrap();
        let secret = user_b.join("secret.txt");
        std::fs::write(&secret, b"bob secret").unwrap();
        std::os::unix::fs::symlink(&secret, dir_a.join("leak.txt")).unwrap();

        let guard_a = std::fs::canonicalize(&user_a).unwrap();
        let guard_b = std::fs::canonicalize(&user_b).unwrap();

        let mut buf = Vec::new();
        write_zip_stream(
            &mut buf,
            vec![
                ZipSourceItem {
                    fs_path: dir_a,
                    guard_root: guard_a,
                    zip_name: "docs".to_string(),
                    is_dir: true,
                },
                ZipSourceItem {
                    fs_path: secret,
                    guard_root: guard_b,
                    zip_name: "bob_shared.txt".to_string(),
                    is_dir: false,
                },
            ],
        )
        .await
        .unwrap();

        let eocd_pos = buf.len() - 22;
        assert_eq!(&buf[eocd_pos..eocd_pos + 4], &[0x50, 0x4b, 0x05, 0x06]);
        let entry_count = u16::from_le_bytes([buf[eocd_pos + 10], buf[eocd_pos + 11]]);
        // Only docs/, docs/ok.txt, and bob_shared.txt — leak.txt must be excluded!
        assert_eq!(entry_count, 3);
        assert!(!buf.windows(8).any(|w| w == b"leak.txt"));
    }

    #[tokio::test]
    async fn test_zip_stream_real_dos_timestamp() {
        let tmp = tempfile::tempdir().unwrap();
        let file_path = tmp.path().join("dated.txt");
        std::fs::write(&file_path, b"timestamp check").unwrap();

        let guard_root = std::fs::canonicalize(tmp.path()).unwrap();
        let mut buf = Vec::new();
        write_zip_stream(
            &mut buf,
            vec![ZipSourceItem {
                fs_path: file_path,
                guard_root,
                zip_name: "dated.txt".to_string(),
                is_dir: false,
            }],
        )
        .await
        .unwrap();

        // Local File Header: mod_time at 10..12, mod_date at 12..14
        let mod_time = u16::from_le_bytes([buf[10], buf[11]]);
        let mod_date = u16::from_le_bytes([buf[12], buf[13]]);
        assert!(mod_time != 0 || mod_date != 0x0021);
        let year = 1980 + ((mod_date >> 9) & 0x7f) as i32;
        assert!(year >= 2024);
    }

    #[tokio::test]
    async fn test_zip_stream_zip64_records_and_extra_field() {
        let tmp = tempfile::tempdir().unwrap();
        let file_path = tmp.path().join("big.bin");
        std::fs::write(&file_path, b"zip64 payload").unwrap();

        let guard_root = std::fs::canonicalize(tmp.path()).unwrap();
        let mut buf = Vec::new();
        write_zip_stream_with_options(
            &mut buf,
            vec![ZipSourceItem {
                fs_path: file_path,
                guard_root,
                zip_name: "big.bin".to_string(),
                is_dir: false,
            }],
            true,
        )
        .await
        .unwrap();

        // Local File Header version needed == 45 and extra len == 20
        assert_eq!(u16::from_le_bytes([buf[4], buf[5]]), VERSION_ZIP64);
        assert_eq!(u16::from_le_bytes([buf[28], buf[29]]), 20);
        // Classic EOCD at end - 22
        let eocd_pos = buf.len() - 22;
        assert_eq!(&buf[eocd_pos..eocd_pos + 4], &[0x50, 0x4b, 0x05, 0x06]);
        // ZIP64 EOCD Locator immediately before classic EOCD (20 bytes)
        let loc_pos = eocd_pos - 20;
        assert_eq!(&buf[loc_pos..loc_pos + 4], &[0x50, 0x4b, 0x06, 0x07]);
        let zip64_eocd_offset =
            u64::from_le_bytes(buf[loc_pos + 8..loc_pos + 16].try_into().unwrap()) as usize;
        // ZIP64 EOCD Record at recorded offset
        assert_eq!(
            &buf[zip64_eocd_offset..zip64_eocd_offset + 4],
            &[0x50, 0x4b, 0x06, 0x06]
        );
        let total_entries = u64::from_le_bytes(
            buf[zip64_eocd_offset + 32..zip64_eocd_offset + 40]
                .try_into()
                .unwrap(),
        );
        assert_eq!(total_entries, 1);
        // Central Directory contains 0x0001 ZIP64 extra field
        assert!(buf.windows(4).any(|w| w == [0x01, 0x00, 0x10, 0x00]));
    }
}
