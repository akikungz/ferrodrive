import { useEffect, useState } from 'react';
import {
  AlertCircle,
  CheckCircle2,
  ChevronDown,
  ChevronUp,
  Loader2,
  Upload,
  X,
} from 'lucide-react';
import { formatBytes } from '../api';
import type { UploadTask } from '../types';

interface UploadTrayProps {
  tasks: UploadTask[];
  onCancel: (taskId: string) => void;
  onDismiss: () => void;
}

export function UploadTray({ tasks, onCancel, onDismiss }: UploadTrayProps) {
  const [collapsed, setCollapsed] = useState(false);

  const activeCount = tasks.filter(
    (t) => t.status === 'queued' || t.status === 'uploading' || t.status === 'assembling'
  ).length;
  const doneCount = tasks.filter((t) => t.status === 'done').length;
  const errorCount = tasks.filter((t) => t.status === 'error').length;
  const skippedCount = tasks.filter((t) => t.status === 'skipped').length;
  const cancelledCount = tasks.filter((t) => t.status === 'cancelled').length;

  useEffect(() => {
    if (tasks.length === 0) return;
    if (activeCount > 0) {
      setCollapsed(false);
      return;
    }
    if (errorCount === 0 && doneCount > 0) {
      const timer = window.setTimeout(() => setCollapsed(true), 4000);
      return () => window.clearTimeout(timer);
    }
  }, [tasks.length, activeCount, errorCount, doneCount]);

  if (tasks.length === 0) return null;

  const headerText =
    activeCount > 0
      ? `Uploading ${activeCount} ${activeCount === 1 ? 'file' : 'files'}...`
      : errorCount > 0
      ? `${doneCount} uploaded, ${errorCount} failed`
      : doneCount > 0
      ? `${doneCount} ${doneCount === 1 ? 'upload' : 'uploads'} complete`
      : cancelledCount > 0 && skippedCount === 0
      ? 'Uploads cancelled'
      : skippedCount > 0 && cancelledCount === 0
      ? `${skippedCount} ${skippedCount === 1 ? 'upload' : 'uploads'} skipped`
      : 'No files uploaded';

  return (
    <div className="fixed bottom-4 right-4 z-40 w-[340px] max-w-[calc(100vw-2rem)] rounded-xl border border-zinc-200 dark:border-zinc-700 bg-white dark:bg-zinc-900 shadow-2xl overflow-hidden">
      {/* Header */}
      <div className="px-3.5 py-2.5 bg-zinc-900 dark:bg-zinc-800 text-white flex items-center justify-between gap-2">
        <div className="flex items-center gap-2 min-w-0 text-xs font-medium">
          {activeCount > 0 ? (
            <Loader2 className="w-4 h-4 animate-spin text-blue-400 shrink-0" />
          ) : errorCount > 0 ? (
            <AlertCircle className="w-4 h-4 text-amber-400 shrink-0" />
          ) : (
            <CheckCircle2 className="w-4 h-4 text-emerald-400 shrink-0" />
          )}
          <span className="truncate">{headerText}</span>
        </div>
        <div className="flex items-center gap-1 shrink-0">
          <button
            onClick={() => setCollapsed((c) => !c)}
            className="p-1 rounded hover:bg-zinc-700 text-zinc-300"
            title={collapsed ? 'Expand' : 'Collapse'}
          >
            {collapsed ? <ChevronUp className="w-4 h-4" /> : <ChevronDown className="w-4 h-4" />}
          </button>
          <button
            onClick={onDismiss}
            className="p-1 rounded hover:bg-zinc-700 text-zinc-300"
            title="Dismiss"
          >
            <X className="w-4 h-4" />
          </button>
        </div>
      </div>

      {/* Body */}
      {!collapsed && (
        <div className="max-h-64 overflow-y-auto divide-y divide-zinc-100 dark:divide-zinc-800">
          {tasks.map((task) => {
            const isActive =
              task.status === 'queued' ||
              task.status === 'uploading' ||
              task.status === 'assembling';
            return (
              <div key={task.id} className="px-3.5 py-2.5 text-xs">
                <div className="flex items-center justify-between gap-2 mb-1">
                  <div className="flex items-center gap-2 min-w-0">
                    <Upload className="w-3.5 h-3.5 text-zinc-400 shrink-0" />
                    <span className="font-medium truncate" title={task.displayName}>
                      {task.displayName}
                    </span>
                  </div>
                  <div className="flex items-center gap-1.5 shrink-0">
                    {task.status === 'done' && (
                      <CheckCircle2 className="w-4 h-4 text-emerald-500" />
                    )}
                    {task.status === 'error' && (
                      <AlertCircle className="w-4 h-4 text-red-500" />
                    )}
                    {isActive && (
                      <button
                        onClick={() => onCancel(task.id)}
                        className="p-0.5 rounded text-zinc-400 hover:text-red-500"
                        title="Cancel upload"
                      >
                        <X className="w-3.5 h-3.5" />
                      </button>
                    )}
                  </div>
                </div>

                {isActive && (
                  <div className="w-full h-1.5 bg-zinc-200 dark:bg-zinc-800 rounded-full overflow-hidden mb-1">
                    <div
                      className={`h-full rounded-full transition-all duration-150 ${
                        task.status === 'assembling'
                          ? 'bg-emerald-500 animate-pulse'
                          : 'bg-blue-600'
                      }`}
                      style={{ width: `${Math.min(100, Math.max(2, task.progress))}%` }}
                    />
                  </div>
                )}

                <div className="flex items-center justify-between text-[11px] text-zinc-500 dark:text-zinc-400">
                  <span>
                    {task.status === 'queued' && 'Waiting...'}
                    {task.status === 'uploading' &&
                      `${formatBytes(task.loadedBytes)} / ${formatBytes(task.totalBytes)}`}
                    {task.status === 'assembling' && 'Finalizing on disk...'}
                    {task.status === 'done' && formatBytes(task.totalBytes)}
                    {task.status === 'skipped' && 'Skipped (already exists)'}
                    {task.status === 'cancelled' && 'Cancelled'}
                    {task.status === 'error' && (
                      <span className="text-red-500">{task.error || 'Upload failed'}</span>
                    )}
                  </span>
                  {task.status === 'uploading' && (
                    <span className="tabular-nums">{Math.round(task.progress)}%</span>
                  )}
                </div>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}
