use std::io::Read;
use std::path::Path;

use super::classify_file;

pub const MAX_CONTENT_FILE_BYTES: u64 = 2 * 1024 * 1024; // 2 MiB per file
pub const MAX_CONTENT_TOTAL_BYTES: u64 = 32 * 1024 * 1024; // 32 MiB total budget per search
pub const MAX_CONTENT_FILES_SCANNED: usize = 2_000;
const MAX_SNIPPET_CHARS: usize = 140;

pub fn is_searchable_text_file(name: &str, size: u64) -> bool {
    if size == 0 || size > MAX_CONTENT_FILE_BYTES {
        return false;
    }
    let (_, ext, cat) = classify_file(name, false);
    if cat == "text" {
        return true;
    }
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "txt"
            | "md"
            | "markdown"
            | "rs"
            | "ts"
            | "tsx"
            | "js"
            | "jsx"
            | "mjs"
            | "cjs"
            | "py"
            | "go"
            | "java"
            | "c"
            | "h"
            | "cpp"
            | "hpp"
            | "cs"
            | "rb"
            | "php"
            | "sh"
            | "bash"
            | "zsh"
            | "sql"
            | "html"
            | "htm"
            | "css"
            | "scss"
            | "json"
            | "yaml"
            | "yml"
            | "toml"
            | "xml"
            | "ini"
            | "conf"
            | "cfg"
            | "env"
            | "log"
            | "csv"
            | "tsv"
    )
}

pub fn find_text_match_in_file(
    path: &Path,
    size: u64,
    needle_lower: &str,
    remaining_budget: &mut u64,
) -> Option<(usize, String)> {
    if *remaining_budget == 0 || size == 0 || size > MAX_CONTENT_FILE_BYTES {
        return None;
    }
    let read_cap = size.min(*remaining_budget) as usize;
    let mut file = std::fs::File::open(path).ok()?;

    // Quick binary sniff on the first 4 KiB
    let mut head = [0u8; 4096];
    let head_cap = read_cap.min(head.len());
    let head_len = file.read(&mut head[..head_cap]).ok()?;
    if head[..head_len].contains(&0u8) {
        *remaining_budget = remaining_budget.saturating_sub(head_len as u64);
        return None;
    }

    let mut buf = Vec::with_capacity(read_cap);
    buf.extend_from_slice(&head[..head_len]);
    if read_cap > head_len {
        let mut rest = file.take((read_cap - head_len) as u64);
        let _ = rest.read_to_end(&mut buf);
    }
    *remaining_budget = remaining_budget.saturating_sub(buf.len() as u64);

    if buf.contains(&0u8) {
        return None;
    }
    let text = std::str::from_utf8(&buf).ok()?;
    for (idx, line) in text.lines().enumerate() {
        if line.to_lowercase().contains(needle_lower) {
            let trimmed = line.trim();
            let snippet = if trimmed.chars().count() > MAX_SNIPPET_CHARS {
                let s: String = trimmed.chars().take(MAX_SNIPPET_CHARS - 1).collect();
                format!("{s}…")
            } else {
                trimmed.to_string()
            };
            return Some((idx + 1, snippet));
        }
    }
    None
}
