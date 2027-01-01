import { useEffect, useState } from 'react';
import { ArrowUp, ChevronRight, Folder, Home, Loader2, X } from 'lucide-react';
import { api } from '../api';
import type { FolderEntry } from '../types';

interface FolderPickerModalProps {
  mode: 'move' | 'copy';
  initialPath: string;
  sourcePaths: string[];
  onConfirm: (destination: string) => Promise<void>;
  onClose: () => void;
}

export function FolderPickerModal({
  mode,
  initialPath,
  sourcePaths,
  onConfirm,
  onClose,
}: FolderPickerModalProps) {
  const [currentPath, setCurrentPath] = useState(initialPath || '/');
  const [parent, setParent] = useState<string | null>(null);
  const [folders, setFolders] = useState<FolderEntry[]>([]);
  const [loading, setLoading] = useState(true);
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const sourceSet = new Set(sourcePaths);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && !submitting) onClose();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [onClose, submitting]);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    setError(null);
    api
      .listFolders(currentPath)
      .then((res) => {
        if (cancelled) return;
        setParent(res.parent);
        setFolders(res.folders);
      })
      .catch((err) => {
        if (!cancelled) setError(err?.message || 'Failed to load folders');
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [currentPath]);

  const handleConfirm = async () => {
    setSubmitting(true);
    setError(null);
    try {
      await onConfirm(currentPath);
      onClose();
    } catch (err: any) {
      setError(err?.message || `Failed to ${mode} items`);
    } finally {
      setSubmitting(false);
    }
  };

  const parts = currentPath.split('/').filter(Boolean);

  return (
    <div
      className="fixed inset-0 z-50 bg-black/50 backdrop-blur-xs flex items-center justify-center p-4"
      onClick={onClose}
    >
      <div
        role="dialog"
        aria-modal="true"
        className="w-full max-w-md rounded-2xl border border-zinc-200 dark:border-zinc-700 bg-white dark:bg-zinc-900 shadow-2xl overflow-hidden flex flex-col max-h-[80vh]"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="px-5 py-3.5 border-b border-zinc-200 dark:border-zinc-800 flex items-center justify-between">
          <h2 className="font-semibold text-sm">
            {mode === 'move' ? 'Move' : 'Copy'} {sourcePaths.length}{' '}
            {sourcePaths.length === 1 ? 'item' : 'items'} to...
          </h2>
          <button
            onClick={onClose}
            className="p-1 rounded-lg text-zinc-500 hover:bg-zinc-100 dark:hover:bg-zinc-800"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        {/* Mini Breadcrumb */}
        <div className="px-4 py-2 bg-zinc-50 dark:bg-zinc-950/50 border-b border-zinc-200 dark:border-zinc-800 flex items-center gap-1 overflow-x-auto text-xs">
          <button
            onClick={() => setCurrentPath('/')}
            className="flex items-center gap-1 px-1.5 py-0.5 rounded hover:bg-zinc-200 dark:hover:bg-zinc-800"
          >
            <Home className="w-3.5 h-3.5" />
            Home
          </button>
          {parts.map((part, idx) => {
            const p = '/' + parts.slice(0, idx + 1).join('/');
            return (
              <div key={p} className="flex items-center shrink-0">
                <ChevronRight className="w-3.5 h-3.5 text-zinc-400" />
                <button
                  onClick={() => setCurrentPath(p)}
                  className="px-1.5 py-0.5 rounded hover:bg-zinc-200 dark:hover:bg-zinc-800 truncate max-w-[140px]"
                >
                  {part}
                </button>
              </div>
            );
          })}
        </div>

        {/* Folder List */}
        <div className="flex-1 overflow-y-auto p-2 min-h-[200px]">
          {loading ? (
            <div className="flex items-center justify-center py-12 text-zinc-500 text-sm gap-2">
              <Loader2 className="w-4 h-4 animate-spin" />
              Loading...
            </div>
          ) : (
            <div className="space-y-0.5">
              {parent !== null && (
                <button
                  onClick={() => setCurrentPath(parent)}
                  className="w-full px-3 py-2 rounded-lg text-sm flex items-center gap-2.5 text-zinc-600 dark:text-zinc-400 hover:bg-zinc-100 dark:hover:bg-zinc-800"
                >
                  <ArrowUp className="w-4 h-4" />
                  <span>Up one level</span>
                </button>
              )}
              {folders.length === 0 ? (
                <div className="text-center py-10 text-xs text-zinc-500 dark:text-zinc-400">
                  No subfolders here
                </div>
              ) : (
                folders.map((folder) => {
                  const disabled = mode === 'move' && sourceSet.has(folder.path);
                  return (
                    <button
                      key={folder.path}
                      disabled={disabled}
                      onClick={() => setCurrentPath(folder.path)}
                      className="w-full px-3 py-2 rounded-lg text-sm flex items-center gap-2.5 hover:bg-zinc-100 dark:hover:bg-zinc-800 disabled:opacity-40 disabled:cursor-not-allowed"
                    >
                      <Folder className="w-4 h-4 text-blue-500 fill-blue-500/15 shrink-0" />
                      <span className="truncate">{folder.name}</span>
                    </button>
                  );
                })
              )}
            </div>
          )}
        </div>

        {error && (
          <div className="px-4 py-2 text-xs text-red-600 dark:text-red-400 bg-red-50 dark:bg-red-950/30 border-t border-red-200 dark:border-red-900">
            {error}
          </div>
        )}

        <div className="px-4 py-3 border-t border-zinc-200 dark:border-zinc-800 flex items-center justify-end gap-2">
          <button
            onClick={onClose}
            className="h-9 px-3.5 rounded-lg text-sm font-medium hover:bg-zinc-100 dark:hover:bg-zinc-800"
          >
            Cancel
          </button>
          <button
            onClick={handleConfirm}
            disabled={submitting}
            className="h-9 px-4 rounded-lg bg-blue-600 hover:bg-blue-700 disabled:opacity-60 text-white text-sm font-medium flex items-center gap-1.5"
          >
            {submitting && <Loader2 className="w-4 h-4 animate-spin" />}
            {mode === 'move' ? 'Move here' : 'Copy here'}
          </button>
        </div>
      </div>
    </div>
  );
}
