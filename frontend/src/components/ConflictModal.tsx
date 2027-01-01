import { useEffect } from 'react';
import { AlertTriangle, CopyPlus, FileX2, RefreshCw, X } from 'lucide-react';
import { formatBytes, formatDate } from '../api';
import type { ConflictEntry } from '../types';

export type ConflictChoice = 'overwrite' | 'keep_both' | 'skip';

interface ConflictModalProps {
  operation: 'upload' | 'move' | 'copy';
  destination: string;
  conflicts: ConflictEntry[];
  onResolve: (choice: ConflictChoice) => void;
  onCancel: () => void;
}

export function ConflictModal({
  operation,
  destination,
  conflicts,
  onResolve,
  onCancel,
}: ConflictModalProps) {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onCancel();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [onCancel]);

  const heading =
    conflicts.length === 1
      ? `"${conflicts[0].name}" already exists`
      : `${conflicts.length} items already exist`;

  const opLabel =
    operation === 'upload' ? 'uploading' : operation === 'move' ? 'moving' : 'copying';

  return (
    <div
      className="fixed inset-0 z-50 bg-black/55 backdrop-blur-xs flex items-center justify-center p-4"
      onClick={onCancel}
    >
      <div
        role="dialog"
        aria-modal="true"
        className="w-full max-w-md rounded-2xl border border-zinc-200 dark:border-zinc-700 bg-white dark:bg-zinc-900 shadow-2xl overflow-hidden"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="px-5 py-3.5 border-b border-zinc-200 dark:border-zinc-800 flex items-center justify-between gap-2">
          <div className="flex items-center gap-2.5 min-w-0">
            <div className="w-8 h-8 rounded-full bg-amber-100 dark:bg-amber-950/50 text-amber-600 dark:text-amber-400 flex items-center justify-center shrink-0">
              <AlertTriangle className="w-4 h-4" />
            </div>
            <h2 className="font-semibold text-sm truncate">{heading}</h2>
          </div>
          <button
            type="button"
            onClick={onCancel}
            className="p-1 rounded-lg text-zinc-500 hover:bg-zinc-100 dark:hover:bg-zinc-800"
            aria-label="Cancel"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-5 space-y-3">
          <p className="text-xs text-zinc-600 dark:text-zinc-400 leading-relaxed">
            Choose how to handle conflicting items when {opLabel} to{' '}
            <span className="font-mono text-zinc-800 dark:text-zinc-200">{destination}</span>:
          </p>

          <ul className="max-h-36 overflow-y-auto rounded-lg border border-zinc-200 dark:border-zinc-800 divide-y divide-zinc-100 dark:divide-zinc-800 text-xs">
            {conflicts.map((c) => (
              <li key={c.name} className="px-3 py-2 flex items-center justify-between gap-2">
                <span className="font-medium truncate" title={c.name}>
                  {c.name}
                </span>
                <span className="text-[11px] text-zinc-500 shrink-0 tabular-nums">
                  {c.isDir ? 'Folder' : formatBytes(c.size)} · {formatDate(c.modifiedAt)}
                </span>
              </li>
            ))}
          </ul>

          <div className="flex flex-col gap-2 pt-1">
            <button
              type="button"
              onClick={() => onResolve('keep_both')}
              className="w-full h-9 px-3.5 rounded-lg bg-blue-600 hover:bg-blue-700 text-white text-xs font-medium flex items-center justify-center gap-2 transition-colors"
            >
              <CopyPlus className="w-4 h-4" />
              Keep Both (rename to e.g. name (1).ext)
            </button>
            <button
              type="button"
              onClick={() => onResolve('overwrite')}
              className="w-full h-9 px-3.5 rounded-lg border border-amber-300 dark:border-amber-800 text-amber-700 dark:text-amber-300 hover:bg-amber-50 dark:hover:bg-amber-950/30 text-xs font-medium flex items-center justify-center gap-2 transition-colors"
            >
              <RefreshCw className="w-4 h-4" />
              Replace Existing
            </button>
            <button
              type="button"
              onClick={() => onResolve('skip')}
              className="w-full h-9 px-3.5 rounded-lg border border-zinc-300 dark:border-zinc-700 hover:bg-zinc-100 dark:hover:bg-zinc-800 text-xs font-medium flex items-center justify-center gap-2 transition-colors"
            >
              <FileX2 className="w-4 h-4" />
              Skip Conflicting
            </button>
          </div>
        </div>

        <div className="px-5 py-2.5 border-t border-zinc-200 dark:border-zinc-800 flex justify-end">
          <button
            type="button"
            onClick={onCancel}
            className="h-8 px-3 rounded-lg text-xs font-medium text-zinc-600 dark:text-zinc-400 hover:bg-zinc-100 dark:hover:bg-zinc-800"
          >
            Cancel
          </button>
        </div>
      </div>
    </div>
  );
}
