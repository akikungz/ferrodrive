import { useCallback, useEffect, useRef, useState } from 'react';
import {
  AlertCircle,
  CheckCircle2,
  ChevronRight,
  Cloud,
  Download,
  Eye,
  Home,
  Loader2,
  Lock,
  UploadCloud,
} from 'lucide-react';
import { api, formatBytes, formatDate } from '../api';
import type { FileItem, PublicShareResponse } from '../types';
import { FileIcon } from './FileIcon';
import { FileListView } from './FileListView';
import { PreviewModal } from './PreviewModal';

interface PublicShareViewProps {
  token: string;
}

export function PublicShareView({ token }: PublicShareViewProps) {
  const [data, setData] = useState<PublicShareResponse | null>(null);
  const [subpath, setSubpath] = useState('/');
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<{ status: number; message: string } | null>(null);

  const [password, setPassword] = useState('');
  const [verifying, setVerifying] = useState(false);
  const [pwError, setPwError] = useState<string | null>(null);

  const [previewItem, setPreviewItem] = useState<FileItem | null>(null);
  const fileInputRef = useRef<HTMLInputElement>(null);
  const [dropActive, setDropActive] = useState(false);
  const [dropItems, setDropItems] = useState<
    Array<{
      id: string;
      name: string;
      size: number;
      progress: number;
      status: 'uploading' | 'done' | 'error';
      savedName?: string;
      error?: string;
    }>
  >([]);

  const handleDropFiles = async (fileList: FileList | File[]) => {
    const files = Array.from(fileList);
    if (files.length === 0) return;
    for (const file of files) {
      const id = `${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
      setDropItems((prev) => [
        { id, name: file.name, size: file.size, progress: 0, status: 'uploading' },
        ...prev,
      ]);
      try {
        const res = await api.publicFileDropUpload({
          token,
          file,
          onProgress: (loaded, total) => {
            const pct = total > 0 ? Math.min(100, Math.round((loaded / total) * 100)) : 100;
            setDropItems((prev) =>
              prev.map((item) => (item.id === id ? { ...item, progress: pct } : item))
            );
          },
        });
        setDropItems((prev) =>
          prev.map((item) =>
            item.id === id
              ? { ...item, status: 'done', progress: 100, savedName: res.name }
              : item
          )
        );
      } catch (err: unknown) {
        const msg = err instanceof Error ? err.message : 'Upload failed';
        setDropItems((prev) =>
          prev.map((item) => (item.id === id ? { ...item, status: 'error', error: msg } : item))
        );
      }
    }
  };

  const loadShare = useCallback(
    async (targetSubpath = '/') => {
      setLoading(true);
      setError(null);
      try {
        const res = await api.getPublicShare(token, targetSubpath);
        setData(res);
        setSubpath(res.subpath || targetSubpath);
      } catch (err: any) {
        setError({
          status: err?.status || 500,
          message: err?.message || 'Unable to load shared item',
        });
      } finally {
        setLoading(false);
      }
    },
    [token]
  );

  useEffect(() => {
    loadShare('/');
  }, [loadShare]);

  const handleVerify = async (e: React.FormEvent) => {
    e.preventDefault();
    setVerifying(true);
    setPwError(null);
    try {
      await api.verifyPublicShare(token, password);
      setPassword('');
      await loadShare('/');
    } catch (err: any) {
      setPwError(err?.message || 'Incorrect password');
    } finally {
      setVerifying(false);
    }
  };

  if (loading && !data) {
    return (
      <div className="min-h-screen flex items-center justify-center bg-zinc-50 dark:bg-zinc-950 text-zinc-500 gap-2">
        <Loader2 className="w-5 h-5 animate-spin" />
        Loading shared link...
      </div>
    );
  }

  if (error) {
    return (
      <div className="min-h-screen flex items-center justify-center p-4 bg-zinc-50 dark:bg-zinc-950">
        <div className="w-full max-w-sm rounded-2xl border border-zinc-200 dark:border-zinc-800 bg-white dark:bg-zinc-900 p-7 text-center shadow-lg">
          <div className="w-12 h-12 rounded-full bg-red-100 dark:bg-red-950/50 text-red-600 dark:text-red-400 flex items-center justify-center mx-auto mb-3">
            <AlertCircle className="w-6 h-6" />
          </div>
          <h1 className="text-base font-semibold">
            {error.status === 410 ? 'Link Expired or Unavailable' : 'Share Not Found'}
          </h1>
          <p className="text-xs text-zinc-500 dark:text-zinc-400 mt-1.5">{error.message}</p>
        </div>
      </div>
    );
  }

  if (!data) return null;

  return (
    <div className="min-h-screen flex flex-col bg-zinc-50 dark:bg-zinc-950">
      {/* Minimal Header */}
      <header className="h-14 px-4 sm:px-6 border-b border-zinc-200 dark:border-zinc-800 bg-white dark:bg-zinc-900 flex items-center justify-between gap-3">
        <div className="flex items-center gap-2 min-w-0">
          <span className="w-8 h-8 rounded-lg bg-blue-600 text-white flex items-center justify-center shrink-0">
            <Cloud className="w-4 h-4" />
          </span>
          <span className="font-semibold text-sm">Ferrodrive</span>
          <ChevronRight className="w-4 h-4 text-zinc-400 shrink-0" />
          <span className="text-sm text-zinc-600 dark:text-zinc-300 truncate">{data.name}</span>
        </div>

        {!data.requiresPassword && data.mode !== 'upload' && (
          <a
            href={api.publicShareDownloadUrl(token, subpath)}
            className="h-9 px-3.5 rounded-lg bg-blue-600 hover:bg-blue-700 text-white text-xs sm:text-sm font-medium flex items-center gap-1.5 shrink-0"
          >
            <Download className="w-4 h-4" />
            <span>{data.isDir ? 'Download ZIP' : 'Download'}</span>
          </a>
        )}
      </header>

      <main className="flex-1 flex flex-col">
        {data.requiresPassword ? (
          <div className="flex-1 flex items-center justify-center p-4">
            <form
              onSubmit={handleVerify}
              className="w-full max-w-sm rounded-2xl border border-zinc-200 dark:border-zinc-800 bg-white dark:bg-zinc-900 shadow-xl p-7 space-y-4"
            >
              <div className="text-center">
                <div className="w-12 h-12 rounded-2xl bg-amber-100 dark:bg-amber-950/50 text-amber-600 dark:text-amber-400 flex items-center justify-center mx-auto mb-3">
                  <Lock className="w-6 h-6" />
                </div>
                <h1 className="text-base font-semibold truncate">{data.name}</h1>
                <p className="text-xs text-zinc-500 dark:text-zinc-400 mt-1">
                  This shared link is password protected.
                </p>
              </div>
              {pwError && (
                <div className="p-2.5 rounded-lg bg-red-50 dark:bg-red-950/40 border border-red-200 dark:border-red-900 text-xs text-red-600 dark:text-red-400">
                  {pwError}
                </div>
              )}
              <input
                type="password"
                required
                autoFocus
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                placeholder="Enter password"
                className="w-full h-10 px-3 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950 focus:outline-none focus:border-blue-500"
              />
              <button
                type="submit"
                disabled={verifying}
                className="w-full h-10 rounded-xl bg-blue-600 hover:bg-blue-700 disabled:opacity-60 text-white text-sm font-medium flex items-center justify-center gap-2"
              >
                {verifying && <Loader2 className="w-4 h-4 animate-spin" />}
                Unlock
              </button>
            </form>
          </div>
        ) : data.mode === 'upload' ? (
          <div className="flex-1 flex items-center justify-center p-4">
            <div className="w-full max-w-lg rounded-2xl border border-zinc-200 dark:border-zinc-800 bg-white dark:bg-zinc-900 p-6 sm:p-8 shadow-lg space-y-5">
              <div className="text-center">
                <div className="w-14 h-14 rounded-2xl bg-indigo-100 dark:bg-indigo-950/50 text-indigo-600 dark:text-indigo-400 flex items-center justify-center mx-auto mb-3">
                  <UploadCloud className="w-7 h-7" />
                </div>
                <h1 className="text-lg font-semibold break-all">Upload files to &ldquo;{data.name}&rdquo;</h1>
                <p className="text-xs text-zinc-500 dark:text-zinc-400 mt-1">
                  This is an upload-only file drop link. Existing folder contents are kept private.
                </p>
                {data.expiresAt && (
                  <p className="text-[11px] text-zinc-400 mt-1">
                    Expires {formatDate(data.expiresAt)}
                  </p>
                )}
              </div>

              <div
                onDragOver={(e) => {
                  e.preventDefault();
                  setDropActive(true);
                }}
                onDragLeave={() => setDropActive(false)}
                onDrop={(e) => {
                  e.preventDefault();
                  setDropActive(false);
                  if (e.dataTransfer.files?.length) {
                    handleDropFiles(e.dataTransfer.files);
                  }
                }}
                onClick={() => fileInputRef.current?.click()}
                className={`rounded-xl border-2 border-dashed p-8 text-center cursor-pointer transition-colors ${
                  dropActive
                    ? 'border-blue-500 bg-blue-50/70 dark:bg-blue-950/30'
                    : 'border-zinc-300 dark:border-zinc-700 hover:border-blue-400 hover:bg-zinc-50 dark:hover:bg-zinc-800/40'
                }`}
              >
                <input
                  ref={fileInputRef}
                  type="file"
                  multiple
                  className="hidden"
                  onChange={(e) => {
                    if (e.target.files?.length) {
                      handleDropFiles(e.target.files);
                    }
                    e.target.value = '';
                  }}
                />
                <UploadCloud className="w-8 h-8 text-zinc-400 mx-auto mb-2" />
                <div className="text-sm font-medium text-zinc-700 dark:text-zinc-200">
                  Drag &amp; drop files here, or click to select
                </div>
                <div className="text-[11px] text-zinc-500 mt-1">
                  Supports large files with chunked upload
                </div>
              </div>

              {dropItems.length > 0 && (
                <ul className="space-y-2 max-h-56 overflow-y-auto">
                  {dropItems.map((item) => (
                    <li
                      key={item.id}
                      className="rounded-lg border border-zinc-200 dark:border-zinc-800 px-3 py-2 text-xs space-y-1"
                    >
                      <div className="flex items-center justify-between gap-2">
                        <span className="font-medium truncate">
                          {item.savedName || item.name}
                        </span>
                        <span className="shrink-0 tabular-nums text-zinc-500">
                          {item.status === 'uploading' && `${item.progress}%`}
                          {item.status === 'done' && (
                            <span className="inline-flex items-center gap-1 text-emerald-600 dark:text-emerald-400">
                              <CheckCircle2 className="w-3.5 h-3.5" />
                              Uploaded
                            </span>
                          )}
                          {item.status === 'error' && (
                            <span className="text-red-500">Failed</span>
                          )}
                        </span>
                      </div>
                      <div className="text-[11px] text-zinc-400">{formatBytes(item.size)}</div>
                      {item.status === 'uploading' && (
                        <div className="h-1 w-full rounded-full bg-zinc-200 dark:bg-zinc-800 overflow-hidden">
                          <div
                            className="h-full bg-blue-600 transition-all"
                            style={{ width: `${item.progress}%` }}
                          />
                        </div>
                      )}
                      {item.error && (
                        <div className="text-[11px] text-red-500">{item.error}</div>
                      )}
                    </li>
                  ))}
                </ul>
              )}
            </div>
          </div>
        ) : data.isDir ? (
          <>
            <div className="px-4 sm:px-6 py-2.5 border-b border-zinc-200 dark:border-zinc-800 flex items-center gap-1 overflow-x-auto text-sm">
              {(data.breadcrumbs || [{ name: data.name, path: '/' }]).map((crumb, idx) => (
                <div key={crumb.path} className="flex items-center shrink-0">
                  {idx > 0 && <ChevronRight className="w-4 h-4 text-zinc-400 mx-0.5" />}
                  <button
                    onClick={() => loadShare(crumb.path)}
                    className="flex items-center gap-1.5 px-2 py-1 rounded-md hover:bg-zinc-200/70 dark:hover:bg-zinc-800"
                  >
                    {idx === 0 && <Home className="w-3.5 h-3.5" />}
                    <span>{crumb.name}</span>
                  </button>
                </div>
              ))}
            </div>
            {(data.items || []).length === 0 ? (
              <div className="flex-1 flex items-center justify-center text-sm text-zinc-500">
                This folder is empty.
              </div>
            ) : (
              <FileListView
                items={data.items || []}
                selectedPaths={new Set()}
                sort="name"
                order="asc"
                onSortChange={() => {}}
                onToggleSelect={() => {}}
                onToggleSelectAll={() => {}}
                onOpenItem={(item) => {
                  if (item.isDir) {
                    loadShare(item.path);
                  } else {
                    setPreviewItem(item);
                  }
                }}
                onDownloadItem={(item) => {
                  window.location.href = api.publicShareDownloadUrl(token, item.path);
                }}
                onShareItem={() => {}}
                onContextMenu={() => {}}
                readOnly
              />
            )}
          </>
        ) : (
          <div className="flex-1 flex items-center justify-center p-4">
            <div className="w-full max-w-md rounded-2xl border border-zinc-200 dark:border-zinc-800 bg-white dark:bg-zinc-900 p-8 text-center shadow-lg">
              <div className="w-16 h-16 rounded-2xl bg-zinc-100 dark:bg-zinc-800 flex items-center justify-center mx-auto mb-4">
                <FileIcon
                  category={data.category || 'other'}
                  extension={data.extension || ''}
                  className="w-9 h-9"
                />
              </div>
              <h1 className="text-lg font-semibold break-all">{data.name}</h1>
              <div className="text-xs text-zinc-500 dark:text-zinc-400 mt-1.5 space-x-2">
                <span>{formatBytes(data.size || 0)}</span>
                {data.modifiedAt && <span>· {formatDate(data.modifiedAt)}</span>}
              </div>
              {data.expiresAt && (
                <div className="text-[11px] text-zinc-400 mt-2">
                  Expires {formatDate(data.expiresAt)}
                </div>
              )}

              <div className="mt-6 flex items-center justify-center gap-2.5">
                {['image', 'video', 'audio', 'pdf', 'text'].includes(data.category || '') && (
                  <button
                    onClick={() =>
                      setPreviewItem({
                        name: data.name,
                        path: '/',
                        isDir: false,
                        size: data.size || 0,
                        modifiedAt: data.modifiedAt || '',
                        mimeType: data.mimeType || 'application/octet-stream',
                        extension: data.extension || '',
                        category: data.category || 'other',
                      })
                    }
                    className="h-10 px-4 rounded-xl border border-zinc-300 dark:border-zinc-700 hover:bg-zinc-100 dark:hover:bg-zinc-800 text-sm font-medium flex items-center gap-2"
                  >
                    <Eye className="w-4 h-4" />
                    Preview
                  </button>
                )}
                <a
                  href={api.publicShareDownloadUrl(token, '/')}
                  className="h-10 px-5 rounded-xl bg-blue-600 hover:bg-blue-700 text-white text-sm font-medium flex items-center gap-2"
                >
                  <Download className="w-4 h-4" />
                  Download
                </a>
              </div>
            </div>
          </div>
        )}
      </main>

      {previewItem && (
        <PreviewModal
          item={previewItem}
          previewUrl={api.publicShareDownloadUrl(token, previewItem.path, true)}
          downloadUrl={api.publicShareDownloadUrl(token, previewItem.path)}
          fetchText={() => api.fetchPublicPreviewText(token, previewItem.path)}
          onClose={() => setPreviewItem(null)}
        />
      )}
    </div>
  );
}
