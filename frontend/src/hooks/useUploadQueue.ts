import { useCallback, useState } from 'react';
import { api, runChunkedUpload } from '../api';
import type { ConflictEntry, ConflictStrategy, ToastMessage, UploadTask } from '../types';
import type { ConflictChoice } from '../components/ConflictModal';

interface UseUploadQueueParams {
  canWrite: boolean;
  currentPath: string;
  currentPathRef: React.MutableRefObject<string>;
  askConflictChoice: (
    operation: 'upload' | 'move' | 'copy',
    destination: string,
    conflicts: ConflictEntry[]
  ) => Promise<ConflictChoice | null>;
  loadFiles: (path: string) => Promise<void>;
  onRefreshStorage?: () => void;
  notify: (type: ToastMessage['type'], msg: string) => void;
}

export function useUploadQueue({
  canWrite,
  currentPath,
  currentPathRef,
  askConflictChoice,
  loadFiles,
  onRefreshStorage,
  notify,
}: UseUploadQueueParams) {
  const [uploads, setUploads] = useState<UploadTask[]>([]);

  const enqueueUploads = useCallback(
    async (entries: Array<{ file: File; relativePath?: string }>) => {
      if (entries.length === 0) return;
      if (!canWrite) {
        notify('error', 'You do not have write permission in this folder');
        return;
      }

      const targetDir = currentPath;
      let filteredEntries = entries;
      let conflictPolicy: ConflictStrategy = 'overwrite';

      try {
        const names = entries.map((e) => e.relativePath || e.file.name);
        const { conflicts } = await api.checkConflicts(targetDir, names);
        if (conflicts.length > 0) {
          const choice = await askConflictChoice('upload', targetDir, conflicts);
          if (!choice) return;
          if (choice === 'skip') {
            const conflictNames = new Set(conflicts.map((c) => c.name));
            filteredEntries = entries.filter(
              (e) => !conflictNames.has(e.relativePath || e.file.name)
            );
            notify(
              'info',
              `Skipped ${entries.length - filteredEntries.length} conflicting file(s)`
            );
            if (filteredEntries.length === 0) return;
            conflictPolicy = 'skip';
          } else {
            conflictPolicy = choice;
          }
        }
      } catch {
        // Proceed with upload; server enforces conflict handling
      }

      const newTasks: UploadTask[] = filteredEntries.map((e) => ({
        id: `${Date.now()}-${Math.random().toString(36).slice(2)}`,
        file: e.file,
        targetDir,
        relativePath: e.relativePath,
        displayName: e.relativePath || e.file.name,
        conflict: conflictPolicy,
        status: 'queued',
        loadedBytes: 0,
        totalBytes: e.file.size,
        progress: 0,
        abortController: new AbortController(),
      }));

      setUploads((prev) => [...newTasks, ...prev]);

      const queue = [...newTasks];
      let completedAny = false;

      const worker = async () => {
        while (queue.length > 0) {
          const task = queue.shift()!;
          if (task.abortController.signal.aborted) continue;

          setUploads((prev) =>
            prev.map((t) => (t.id === task.id ? { ...t, status: 'uploading' } : t))
          );

          try {
            const result = await runChunkedUpload({
              file: task.file,
              targetDir: task.targetDir,
              relativePath: task.relativePath,
              conflict: task.conflict,
              signal: task.abortController.signal,
              onInit: (uploadId) => {
                setUploads((prev) =>
                  prev.map((t) => (t.id === task.id ? { ...t, uploadId } : t))
                );
              },
              onProgress: (loadedBytes, totalBytes, status) => {
                const progress = totalBytes === 0 ? 100 : (loadedBytes / totalBytes) * 100;
                setUploads((prev) =>
                  prev.map((t) =>
                    t.id === task.id ? { ...t, loadedBytes, progress, status } : t
                  )
                );
              },
            });
            if (result.skipped) {
              setUploads((prev) =>
                prev.map((t) => (t.id === task.id ? { ...t, status: 'skipped' } : t))
              );
            } else {
              completedAny = true;
              setUploads((prev) =>
                prev.map((t) =>
                  t.id === task.id
                    ? { ...t, status: 'done', progress: 100, loadedBytes: t.totalBytes }
                    : t
                )
              );
            }
          } catch (err: unknown) {
            if (err instanceof DOMException && err.name === 'AbortError') {
              setUploads((prev) =>
                prev.map((t) => (t.id === task.id ? { ...t, status: 'cancelled' } : t))
              );
            } else {
              const msg = err instanceof Error ? err.message : 'Failed';
              setUploads((prev) =>
                prev.map((t) =>
                  t.id === task.id ? { ...t, status: 'error', error: msg } : t
                )
              );
            }
          }
        }
      };

      await Promise.all([worker(), worker()]);
      if (completedAny) {
        if (currentPathRef.current === targetDir) {
          void loadFiles(targetDir);
        } else {
          onRefreshStorage?.();
        }
      }
    },
    [askConflictChoice, canWrite, currentPath, currentPathRef, loadFiles, notify, onRefreshStorage]
  );

  const handleCancelUpload = useCallback((taskId: string) => {
    setUploads((prev) => {
      const task = prev.find((t) => t.id === taskId);
      if (task) {
        task.abortController.abort();
        if (task.uploadId) {
          api.cancelUpload(task.uploadId).catch(() => {});
        }
      }
      return prev.map((t) => (t.id === taskId ? { ...t, status: 'cancelled' } : t));
    });
  }, []);

  const clearUploads = useCallback(() => {
    setUploads((prev) => {
      for (const task of prev) {
        if (
          task.status === 'queued' ||
          task.status === 'uploading' ||
          task.status === 'assembling'
        ) {
          task.abortController.abort();
          if (task.uploadId) {
            api.cancelUpload(task.uploadId).catch(() => {});
          }
        }
      }
      return [];
    });
  }, []);

  return { uploads, enqueueUploads, handleCancelUpload, clearUploads };
}
