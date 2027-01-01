import { useEffect, useRef, useState } from 'react';
import {
  Check,
  Copy,
  Download,
  Eye,
  Folder,
  FolderInput,
  FolderOpen,
  Hash,
  Info,
  Link2,
  Loader2,
  Lock,
  Star,
  Trash2,
  Users,
  X,
} from 'lucide-react';
import { api, formatBytes, formatDate } from '../api';
import type { FileDetailsDto, FileItem } from '../types';
import { FileIcon } from './FileIcon';

interface DetailsPanelProps {
  open: boolean;
  targetPath: string | null;
  selectedItems: FileItem[];
  refreshKey: number;
  canWrite: boolean;
  onClose: () => void;
  onNavigate: (path: string) => void;
  onOpenItem: (item: FileItem) => void;
  onDownload: (items: FileItem[]) => void;
  onShare: (item: FileItem) => void;
  onMove: () => void;
  onDelete: () => void;
  onToggleStar: (item: FileItem) => void;
  onNotify: (type: 'success' | 'error' | 'info', msg: string) => void;
}

export function DetailsPanel({
  open,
  targetPath,
  selectedItems,
  refreshKey,
  canWrite,
  onClose,
  onNavigate,
  onOpenItem,
  onDownload,
  onShare,
  onMove,
  onDelete,
  onToggleStar,
  onNotify,
}: DetailsPanelProps) {
  const [details, setDetails] = useState<FileDetailsDto | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [thumbFailed, setThumbFailed] = useState(false);
  const [hashing, setHashing] = useState(false);
  const [copiedHash, setCopiedHash] = useState(false);
  const [isDesktop, setIsDesktop] = useState(() =>
    typeof window !== 'undefined' ? window.matchMedia('(min-width: 1024px)').matches : true
  );
  const hashReqRef = useRef(0);
  const effectivePathRef = useRef<string | null>(null);

  useEffect(() => {
    const mq = window.matchMedia('(min-width: 1024px)');
    const onChange = (e: MediaQueryListEvent) => setIsDesktop(e.matches);
    setIsDesktop(mq.matches);
    mq.addEventListener('change', onChange);
    return () => mq.removeEventListener('change', onChange);
  }, []);

  const isMulti = selectedItems.length > 1;
  const singleSelected = selectedItems.length === 1 ? selectedItems[0] : null;
  const effectivePath = isMulti ? null : targetPath;

  useEffect(() => {
    effectivePathRef.current = effectivePath;
    setThumbFailed(false);
    setCopiedHash(false);
    setError(null);
    setHashing(false);
    hashReqRef.current++;
    if (!open || !effectivePath) {
      setDetails(null);
      return;
    }

    let cancelled = false;
    setLoading(true);
    api
      .getFileDetails(effectivePath, false)
      .then((res) => {
        if (!cancelled) {
          setDetails(res);
          setError(null);
        }
      })
      .catch((err: unknown) => {
        if (!cancelled) {
          setDetails(null);
          setError(err instanceof Error ? err.message : 'Failed to load details');
        }
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });

    return () => {
      cancelled = true;
    };
  }, [open, effectivePath, refreshKey]);

  if (!open) return null;

  const handleCalculateChecksum = async () => {
    if (!effectivePath) return;
    const reqPath = effectivePath;
    const reqId = ++hashReqRef.current;
    setHashing(true);
    try {
      const res = await api.getFileDetails(reqPath, true);
      if (reqId === hashReqRef.current && effectivePathRef.current === reqPath) {
        setDetails(res);
      }
    } catch (err: unknown) {
      if (reqId === hashReqRef.current && effectivePathRef.current === reqPath) {
        onNotify('error', err instanceof Error ? err.message : 'Checksum calculation failed');
      }
    } finally {
      if (reqId === hashReqRef.current) {
        setHashing(false);
      }
    }
  };

  const handleCopyHash = async (hash: string) => {
    try {
      await navigator.clipboard.writeText(hash);
      setCopiedHash(true);
      setTimeout(() => setCopiedHash(false), 1800);
      onNotify('success', 'SHA-256 checksum copied');
    } catch {
      onNotify('error', 'Clipboard copy failed');
    }
  };

  const multiFolders = selectedItems.filter((i) => i.isDir).length;
  const multiFiles = selectedItems.length - multiFolders;
  const multiBytes = selectedItems
    .filter((i) => !i.isDir)
    .reduce((sum, i) => sum + (i.size || 0), 0);

  const canShareCurrent =
    details && details.permission === 'owner' && details.path !== '/';

  const previewItemForAction: FileItem | null = singleSelected
    ? singleSelected
    : details && details.path !== '/'
    ? {
        name: details.name,
        path: details.path,
        isDir: details.isDir,
        size: details.size,
        modifiedAt: details.modifiedAt,
        mimeType: details.mimeType,
        extension: details.extension,
        category: details.category,
        permission: details.permission,
        starred: details.starred ?? undefined,
      }
    : null;

  const content = (
    <div className="h-full flex flex-col bg-white dark:bg-zinc-900">
      {/* Header */}
      <div className="shrink-0 h-12 px-4 border-b border-zinc-200 dark:border-zinc-800 flex items-center justify-between gap-2">
        <div className="flex items-center gap-2 min-w-0">
          <Info className="w-4 h-4 text-blue-500 shrink-0" />
          <h2 className="text-xs font-semibold uppercase tracking-wide text-zinc-700 dark:text-zinc-200 truncate">
            {isMulti ? `${selectedItems.length} Selected` : 'Details'}
          </h2>
        </div>
        <button
          onClick={onClose}
          className="p-1.5 rounded-lg text-zinc-500 hover:text-zinc-800 dark:hover:text-zinc-200 hover:bg-zinc-100 dark:hover:bg-zinc-800"
          aria-label="Close details panel"
          title="Close details panel (Alt+I)"
        >
          <X className="w-4 h-4" />
        </button>
      </div>

      {/* Body */}
      <div className="flex-1 min-h-0 overflow-y-auto p-4 space-y-5">
        {isMulti ? (
          <div className="space-y-4">
            <div className="rounded-xl border border-zinc-200 dark:border-zinc-800 bg-zinc-50 dark:bg-zinc-950/60 py-8 px-4 flex flex-col items-center text-center gap-2">
              <div className="w-12 h-12 rounded-xl bg-blue-100 dark:bg-blue-950/60 text-blue-600 dark:text-blue-400 flex items-center justify-center font-semibold text-base">
                {selectedItems.length}
              </div>
              <div className="text-sm font-medium text-zinc-900 dark:text-zinc-100">
                Multiple items selected
              </div>
              <div className="text-xs text-zinc-500 dark:text-zinc-400">
                {multiFolders > 0 ? `${multiFolders} folder${multiFolders > 1 ? 's' : ''}` : ''}
                {multiFolders > 0 && multiFiles > 0 ? ' · ' : ''}
                {multiFiles > 0 ? `${multiFiles} file${multiFiles > 1 ? 's' : ''}` : ''}
              </div>
              {multiBytes > 0 && (
                <div className="text-xs font-medium text-zinc-700 dark:text-zinc-300 tabular-nums">
                  {formatBytes(multiBytes)} (files)
                </div>
              )}
            </div>

            <div className="grid grid-cols-1 gap-2">
              <button
                onClick={() => onDownload(selectedItems)}
                className="h-9 px-3 rounded-lg border border-zinc-200 dark:border-zinc-700 hover:bg-zinc-100 dark:hover:bg-zinc-800 text-xs font-medium flex items-center justify-center gap-1.5"
              >
                <Download className="w-3.5 h-3.5" />
                Download ZIP
              </button>
              {canWrite && (
                <>
                  <button
                    onClick={onMove}
                    className="h-9 px-3 rounded-lg border border-zinc-200 dark:border-zinc-700 hover:bg-zinc-100 dark:hover:bg-zinc-800 text-xs font-medium flex items-center justify-center gap-1.5"
                  >
                    <FolderInput className="w-3.5 h-3.5" />
                    Move to...
                  </button>
                  <button
                    onClick={onDelete}
                    className="h-9 px-3 rounded-lg border border-red-200 dark:border-red-900/60 text-red-600 dark:text-red-400 hover:bg-red-50 dark:hover:bg-red-950/30 text-xs font-medium flex items-center justify-center gap-1.5"
                  >
                    <Trash2 className="w-3.5 h-3.5" />
                    Delete
                  </button>
                </>
              )}
            </div>
          </div>
        ) : !effectivePath ? (
          <div className="py-16 text-center space-y-2">
            <Info className="w-8 h-8 mx-auto text-zinc-300 dark:text-zinc-700" />
            <p className="text-xs text-zinc-500 dark:text-zinc-400">
              Select a file or folder to view its details.
            </p>
          </div>
        ) : loading && !details ? (
          <div className="py-16 flex items-center justify-center gap-2 text-xs text-zinc-500">
            <Loader2 className="w-4 h-4 animate-spin" />
            Loading details...
          </div>
        ) : error ? (
          <div className="rounded-xl border border-red-200 dark:border-red-900/60 bg-red-50 dark:bg-red-950/20 p-3 text-xs text-red-600 dark:text-red-400">
            {error}
          </div>
        ) : details ? (
          <>
            {/* Visual preview card */}
            <div className="space-y-3">
              <button
                type="button"
                onClick={() => {
                  if (previewItemForAction) onOpenItem(previewItemForAction);
                }}
                disabled={!previewItemForAction}
                className={`w-full rounded-xl border border-zinc-200 dark:border-zinc-800 bg-zinc-50 dark:bg-zinc-950/60 overflow-hidden flex items-center justify-center ${
                  details.category === 'image' && !thumbFailed ? 'h-44' : 'h-28'
                } ${previewItemForAction ? 'hover:border-blue-400 dark:hover:border-blue-600 transition-colors cursor-pointer' : 'cursor-default'}`}
                title={
                  previewItemForAction
                    ? details.isDir
                      ? 'Open folder'
                      : 'Preview file'
                    : undefined
                }
              >
                {details.category === 'image' && !thumbFailed ? (
                  <img
                    src={
                      details.extension.toLowerCase() === 'svg'
                        ? api.previewUrl(details.path)
                        : api.thumbnailUrl(details.path, 400)
                    }
                    alt={details.name}
                    onError={() => setThumbFailed(true)}
                    className="w-full h-full object-contain bg-zinc-100 dark:bg-zinc-950"
                  />
                ) : (
                  <FileIcon
                    category={details.category}
                    extension={details.extension}
                    className="w-12 h-12"
                  />
                )}
              </button>

              <div className="flex items-start justify-between gap-2">
                <div className="min-w-0">
                  <div className="text-sm font-semibold text-zinc-900 dark:text-zinc-100 break-words leading-snug">
                    {details.name}
                  </div>
                  <div className="text-[11px] text-zinc-500 dark:text-zinc-400 mt-0.5">
                    {details.typeLabel}
                    {details.imageWidth && details.imageHeight
                      ? ` · ${details.imageWidth.toLocaleString()} × ${details.imageHeight.toLocaleString()} px`
                      : ''}
                  </div>
                </div>
                {previewItemForAction && details.starred !== null && (
                  <button
                    onClick={() => onToggleStar(previewItemForAction)}
                    className="p-1.5 rounded-lg hover:bg-zinc-100 dark:hover:bg-zinc-800 shrink-0"
                    title={details.starred ? 'Unstar' : 'Star'}
                    aria-label={details.starred ? 'Unstar item' : 'Star item'}
                  >
                    <Star
                      className={`w-4 h-4 ${
                        details.starred ? 'text-amber-500' : 'text-zinc-400'
                      }`}
                      fill={details.starred ? 'currentColor' : 'none'}
                    />
                  </button>
                )}
              </div>

              {previewItemForAction && (
                <div className="flex items-center gap-1.5 flex-wrap">
                  <button
                    onClick={() => onOpenItem(previewItemForAction)}
                    className="flex-1 min-w-[78px] h-8 px-2.5 rounded-lg bg-blue-600 hover:bg-blue-700 text-white text-xs font-medium inline-flex items-center justify-center gap-1.5"
                  >
                    {details.isDir ? (
                      <FolderOpen className="w-3.5 h-3.5" />
                    ) : (
                      <Eye className="w-3.5 h-3.5" />
                    )}
                    {details.isDir ? 'Open' : 'Preview'}
                  </button>
                  <button
                    onClick={() => onDownload([previewItemForAction])}
                    className="h-8 px-2.5 rounded-lg border border-zinc-200 dark:border-zinc-700 hover:bg-zinc-100 dark:hover:bg-zinc-800 text-xs font-medium inline-flex items-center justify-center gap-1"
                    title={details.isDir ? 'Download ZIP' : 'Download'}
                  >
                    <Download className="w-3.5 h-3.5" />
                  </button>
                  {canShareCurrent && (
                    <button
                      onClick={() => onShare(previewItemForAction)}
                      className="h-8 px-2.5 rounded-lg border border-zinc-200 dark:border-zinc-700 hover:bg-zinc-100 dark:hover:bg-zinc-800 text-xs font-medium inline-flex items-center justify-center gap-1.5"
                    >
                      <Link2 className="w-3.5 h-3.5" />
                      Share
                    </button>
                  )}
                </div>
              )}
            </div>

            {/* Sharing / Access section */}
            {canShareCurrent && previewItemForAction && (
              <div className="pt-4 border-t border-zinc-200 dark:border-zinc-800 space-y-2">
                <div className="flex items-center justify-between">
                  <span className="text-[11px] font-semibold uppercase tracking-wide text-zinc-500 dark:text-zinc-400">
                    Access
                  </span>
                  <button
                    onClick={() => onShare(previewItemForAction)}
                    className="text-[11px] font-medium text-blue-600 dark:text-blue-400 hover:underline"
                  >
                    Manage
                  </button>
                </div>
                {details.sharedWith.length === 0 && (details.publicLinkCount ?? 0) === 0 ? (
                  <div className="flex items-center gap-2 text-xs text-zinc-500 dark:text-zinc-400">
                    <Lock className="w-3.5 h-3.5 shrink-0" />
                    <span>Private — only you have access</span>
                  </div>
                ) : (
                  <div className="space-y-1.5">
                    {details.sharedWith.length > 0 && (
                      <div className="flex flex-wrap gap-1.5">
                        {details.sharedWith.map((g) => (
                          <span
                            key={g.username}
                            className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-[11px] bg-zinc-100 dark:bg-zinc-800 text-zinc-700 dark:text-zinc-200"
                          >
                            <Users className="w-3 h-3 text-zinc-400" />
                            <span>{g.displayName}</span>
                            <span className="text-[10px] text-zinc-400 capitalize">
                              {g.permission}
                            </span>
                          </span>
                        ))}
                      </div>
                    )}
                    {(details.publicLinkCount ?? 0) > 0 && (
                      <div className="flex items-center gap-1.5 text-xs text-blue-600 dark:text-blue-400">
                        <Link2 className="w-3.5 h-3.5" />
                        <span>
                          {details.publicLinkCount} active public link
                          {details.publicLinkCount! > 1 ? 's' : ''}
                        </span>
                      </div>
                    )}
                  </div>
                )}
              </div>
            )}

            {/* Metadata details */}
            <div className="pt-4 border-t border-zinc-200 dark:border-zinc-800 space-y-3">
              <div className="text-[11px] font-semibold uppercase tracking-wide text-zinc-500 dark:text-zinc-400">
                Properties
              </div>

              <dl className="space-y-2.5 text-xs">
                <div>
                  <dt className="text-zinc-500 dark:text-zinc-400 mb-0.5">Type</dt>
                  <dd className="text-zinc-900 dark:text-zinc-100 font-medium flex items-center gap-1.5 flex-wrap">
                    <span>{details.typeLabel}</span>
                    {!details.isDir && details.mimeType && (
                      <span className="px-1.5 py-0.5 rounded bg-zinc-100 dark:bg-zinc-800 text-[10px] font-mono text-zinc-500 dark:text-zinc-400 font-normal">
                        {details.mimeType}
                      </span>
                    )}
                  </dd>
                </div>

                <div>
                  <dt className="text-zinc-500 dark:text-zinc-400 mb-0.5">Size</dt>
                  <dd className="text-zinc-900 dark:text-zinc-100 font-medium tabular-nums">
                    {formatBytes(details.size)}
                    {details.isDir && details.folderStats && (
                      <span className="block text-[11px] font-normal text-zinc-500 dark:text-zinc-400 mt-0.5">
                        {details.folderStats.files.toLocaleString()} file
                        {details.folderStats.files !== 1 ? 's' : ''} ·{' '}
                        {details.folderStats.folders.toLocaleString()} folder
                        {details.folderStats.folders !== 1 ? 's' : ''}
                        {details.folderStats.truncated ? ' (capped)' : ''}
                      </span>
                    )}
                  </dd>
                </div>

                {details.imageWidth && details.imageHeight && (
                  <div>
                    <dt className="text-zinc-500 dark:text-zinc-400 mb-0.5">Dimensions</dt>
                    <dd className="text-zinc-900 dark:text-zinc-100 font-medium tabular-nums">
                      {details.imageWidth.toLocaleString()} × {details.imageHeight.toLocaleString()}{' '}
                      px
                    </dd>
                  </div>
                )}

                <div>
                  <dt className="text-zinc-500 dark:text-zinc-400 mb-1">Location</dt>
                  <dd>
                    {details.parentPath ? (
                      <button
                        type="button"
                        onClick={() => onNavigate(details.parentPath!)}
                        className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg border border-zinc-200 dark:border-zinc-700 hover:bg-zinc-100 dark:hover:bg-zinc-800 text-zinc-800 dark:text-zinc-200 font-medium transition-colors max-w-full"
                      >
                        <Folder className="w-3.5 h-3.5 text-zinc-400 shrink-0" />
                        <span className="truncate">{details.locationLabel}</span>
                      </button>
                    ) : (
                      <span className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg border border-zinc-200 dark:border-zinc-800 bg-zinc-50 dark:bg-zinc-950/50 text-zinc-700 dark:text-zinc-300 font-medium">
                        <Folder className="w-3.5 h-3.5 text-zinc-400 shrink-0" />
                        <span>{details.locationLabel}</span>
                      </span>
                    )}
                  </dd>
                </div>

                <div>
                  <dt className="text-zinc-500 dark:text-zinc-400 mb-0.5">Owner</dt>
                  <dd className="text-zinc-900 dark:text-zinc-100 font-medium flex items-center gap-1.5">
                    <span>{details.permission === 'owner' ? `${details.owner} (you)` : details.owner}</span>
                    {details.permission !== 'owner' && (
                      <span className="px-1.5 py-0.5 rounded bg-zinc-100 dark:bg-zinc-800 text-[10px] capitalize text-zinc-500 dark:text-zinc-400">
                        {details.permission}
                      </span>
                    )}
                  </dd>
                </div>

                <div>
                  <dt className="text-zinc-500 dark:text-zinc-400 mb-0.5">Modified</dt>
                  <dd className="text-zinc-900 dark:text-zinc-100 font-medium">
                    {formatDate(details.modifiedAt)}
                  </dd>
                </div>

                {details.createdAt && (
                  <div>
                    <dt className="text-zinc-500 dark:text-zinc-400 mb-0.5">Created</dt>
                    <dd className="text-zinc-900 dark:text-zinc-100 font-medium">
                      {formatDate(details.createdAt)}
                    </dd>
                  </div>
                )}

                {details.accessedAt && (
                  <div>
                    <dt className="text-zinc-500 dark:text-zinc-400 mb-0.5">Accessed</dt>
                    <dd className="text-zinc-900 dark:text-zinc-100 font-medium">
                      {formatDate(details.accessedAt)}
                    </dd>
                  </div>
                )}

                {details.permissionsMode && (
                  <div>
                    <dt className="text-zinc-500 dark:text-zinc-400 mb-0.5">Permissions</dt>
                    <dd>
                      <code className="px-1.5 py-0.5 rounded bg-zinc-100 dark:bg-zinc-800 text-[11px] font-mono text-zinc-700 dark:text-zinc-300">
                        {details.permissionsMode}
                      </code>
                    </dd>
                  </div>
                )}
              </dl>
            </div>

            {/* On-demand SHA-256 checksum */}
            {!details.isDir && (
              <div className="pt-4 border-t border-zinc-200 dark:border-zinc-800 space-y-2">
                <div className="text-[11px] font-semibold uppercase tracking-wide text-zinc-500 dark:text-zinc-400 flex items-center gap-1.5">
                  <Hash className="w-3.5 h-3.5" />
                  Checksum (SHA-256)
                </div>
                {details.sha256 ? (
                  <div className="space-y-1.5">
                    <code
                      data-testid="details-sha256"
                      className="block p-2 rounded-lg bg-zinc-100 dark:bg-zinc-950 border border-zinc-200 dark:border-zinc-800 text-[10px] font-mono break-all text-zinc-700 dark:text-zinc-300 select-all"
                    >
                      {details.sha256}
                    </code>
                    <button
                      type="button"
                      onClick={() => void handleCopyHash(details.sha256!)}
                      className="h-7 px-2.5 rounded-lg border border-zinc-200 dark:border-zinc-700 hover:bg-zinc-100 dark:hover:bg-zinc-800 text-[11px] font-medium inline-flex items-center gap-1"
                    >
                      {copiedHash ? (
                        <>
                          <Check className="w-3 h-3 text-emerald-500" />
                          Copied
                        </>
                      ) : (
                        <>
                          <Copy className="w-3 h-3" />
                          Copy SHA-256
                        </>
                      )}
                    </button>
                  </div>
                ) : details.checksumTooLarge ? (
                  <p className="text-[11px] text-zinc-500 dark:text-zinc-400">
                    File exceeds the 256 MB inline checksum limit.
                  </p>
                ) : (
                  <button
                    type="button"
                    onClick={() => void handleCalculateChecksum()}
                    disabled={hashing}
                    className="w-full h-8 px-3 rounded-lg border border-zinc-200 dark:border-zinc-700 hover:bg-zinc-100 dark:hover:bg-zinc-800 disabled:opacity-60 text-xs font-medium inline-flex items-center justify-center gap-1.5"
                  >
                    {hashing ? (
                      <>
                        <Loader2 className="w-3.5 h-3.5 animate-spin" />
                        Calculating...
                      </>
                    ) : (
                      <>
                        <Hash className="w-3.5 h-3.5" />
                        Calculate SHA-256
                      </>
                    )}
                  </button>
                )}
              </div>
            )}
          </>
        ) : null}
      </div>
    </div>
  );

  if (isDesktop) {
    return (
      <aside
        aria-label="File details"
        className="w-[308px] xl:w-[324px] shrink-0 h-full overflow-hidden border-l border-zinc-200 dark:border-zinc-800"
      >
        {content}
      </aside>
    );
  }

  return (
    <div className="fixed inset-0 z-40 flex justify-end">
      <div
        className="fixed inset-0 bg-black/40 backdrop-blur-[1px]"
        onClick={onClose}
      />
      <aside
        aria-label="File details"
        className="relative z-50 w-[320px] max-w-[90vw] h-full border-l border-zinc-200 dark:border-zinc-800 shadow-2xl"
      >
        {content}
      </aside>
    </div>
  );
}
