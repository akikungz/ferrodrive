import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  AlertCircle,
  CheckCircle2,
  FolderOpen,
  Info,
  Loader2,
  Upload,
} from 'lucide-react';
import { api, runChunkedUpload } from './api';
import { AdminSettingsModal } from './components/AdminSettingsModal';
import { BreadcrumbBar } from './components/BreadcrumbBar';
import { ChangePasswordModal } from './components/ChangePasswordModal';
import { ConflictModal, type ConflictChoice } from './components/ConflictModal';
import { ContextMenu, type ContextMenuState } from './components/ContextMenu';
import { ConfirmDeleteModal, TextPromptModal } from './components/DialogModals';
import { FileGridView } from './components/FileGridView';
import { isInternalDrag, isInvalidDropTarget, parentOfPath } from './utils/dragMove';
import { FileListView } from './components/FileListView';
import { FolderPickerModal } from './components/FolderPickerModal';
import { LoginView } from './components/LoginView';
import { PreviewModal } from './components/PreviewModal';
import { PublicShareView } from './components/PublicShareView';
import { ShareModal } from './components/ShareModal';
import { Sidebar } from './components/Sidebar';
import { TopBar } from './components/TopBar';
import { StorageView } from './components/StorageView';
import { TrashView } from './components/TrashView';
import { UploadTray } from './components/UploadTray';
import type {
  AccessPermission,
  AuthMode,
  BreadcrumbItem,
  ConflictEntry,
  ConflictStrategy,
  FileItem,
  FileScope,
  SortField,
  SortOrder,
  StorageInfo,
  ThemeMode,
  ToastMessage,
  TrashItemDto,
  UploadTask,
  UserProfile,
  ViewMode,
} from './types';

function sanitizeTheme(raw: unknown): ThemeMode {
  if (raw === 'dark') return 'dark';
  if (raw === 'light') return 'light';
  return 'system';
}

function sanitizeViewMode(raw: unknown): ViewMode {
  return raw === 'grid' ? 'grid' : 'list';
}

function applyTheme(mode: ThemeMode) {
  const root = document.documentElement;
  if (mode === 'dark') {
    root.classList.add('dark');
  } else if (mode === 'light') {
    root.classList.remove('dark');
  } else {
    const prefersDark = window.matchMedia('(prefers-color-scheme: dark)').matches;
    root.classList.toggle('dark', prefersDark);
  }
}

async function readDroppedEntries(
  dataTransfer: DataTransfer
): Promise<Array<{ file: File; relativePath?: string }>> {
  const results: Array<{ file: File; relativePath?: string }> = [];

  const readEntry = async (entry: FileSystemEntry, prefix = ''): Promise<void> => {
    if (entry.isFile) {
      const fileEntry = entry as FileSystemFileEntry;
      const file = await new Promise<File>((resolve, reject) => fileEntry.file(resolve, reject));
      results.push({
        file,
        relativePath: prefix ? `${prefix}/${file.name}` : undefined,
      });
    } else if (entry.isDirectory) {
      const dirEntry = entry as FileSystemDirectoryEntry;
      const reader = dirEntry.createReader();
      const nextPrefix = prefix ? `${prefix}/${entry.name}` : entry.name;
      while (true) {
        const entries = await new Promise<FileSystemEntry[]>((resolve, reject) =>
          reader.readEntries(resolve, reject)
        );
        if (entries.length === 0) break;
        for (const child of entries) {
          await readEntry(child, nextPrefix);
        }
      }
    }
  };

  const items = Array.from(dataTransfer.items || []);
  const entries = items
    .map((item) => item.webkitGetAsEntry?.())
    .filter((e): e is FileSystemEntry => e != null);

  if (entries.length > 0) {
    for (const entry of entries) {
      await readEntry(entry);
    }
    return results;
  }

  for (const file of Array.from(dataTransfer.files || [])) {
    results.push({ file });
  }
  return results;
}

export default function App() {
  const shareMatch = window.location.pathname.match(/^\/s\/([^/]+)/);
  if (shareMatch) {
    return <PublicShareRoute token={decodeURIComponent(shareMatch[1])} />;
  }
  return <DriveApp />;
}

function PublicShareRoute({ token }: { token: string }) {
  useEffect(() => {
    const saved = sanitizeTheme(localStorage.getItem('ferrodrive_theme'));
    applyTheme(saved);
  }, []);
  return <PublicShareView token={token} />;
}

function DriveApp() {
  const [authLoading, setAuthLoading] = useState(true);
  const [user, setUser] = useState<UserProfile | null>(null);
  const [authMode, setAuthMode] = useState<AuthMode>({
    appName: 'Ferrodrive',
    oidcEnabled: false,
    localEnabled: true,
    allowPublicShares: true,
    userIsolationMode: 'per_user',
  });

  const [theme, setTheme] = useState<ThemeMode>(() =>
    sanitizeTheme(localStorage.getItem('ferrodrive_theme'))
  );
  const [viewMode, setViewMode] = useState<ViewMode>(() =>
    sanitizeViewMode(localStorage.getItem('ferrodrive_view'))
  );

  const [currentPath, setCurrentPath] = useState(() => {
    const p = new URLSearchParams(window.location.search).get('path');
    return p && p.startsWith('/') ? p : '/';
  });
  const [scope, setScope] = useState<FileScope>('home');
  const [permission, setPermission] = useState<AccessPermission>('owner');
  const [breadcrumbs, setBreadcrumbs] = useState<BreadcrumbItem[]>([
    { name: 'My Home', path: '/' },
  ]);
  const [items, setItems] = useState<FileItem[]>([]);
  const [trashItems, setTrashItems] = useState<TrashItemDto[]>([]);
  const [trashRetentionDays, setTrashRetentionDays] = useState(30);
  const [selectedTrashIds, setSelectedTrashIds] = useState<Set<string>>(new Set());
  const [permanentDeleteTrash, setPermanentDeleteTrash] = useState<TrashItemDto[] | null>(null);
  const [confirmEmptyTrash, setConfirmEmptyTrash] = useState(false);
  const [storage, setStorage] = useState<StorageInfo | null>(null);
  const [loadingFiles, setLoadingFiles] = useState(false);

  const [sort, setSort] = useState<SortField>('name');
  const [order, setOrder] = useState<SortOrder>('asc');
  const [search, setSearch] = useState('');
  const [recursiveSearch, setRecursiveSearch] = useState(false);
  const [sidebarCollapsed, setSidebarCollapsed] = useState(
    () => localStorage.getItem('ferrodrive_sidebar_collapsed') === '1'
  );
  const [mobileMenuOpen, setMobileMenuOpen] = useState(false);

  const [selectedPaths, setSelectedPaths] = useState<Set<string>>(new Set());
  const lastSelectedRef = useRef<string | null>(null);

  const [contextMenu, setContextMenu] = useState<ContextMenuState | null>(null);
  const [previewItem, setPreviewItem] = useState<FileItem | null>(null);
  const [previewInitialEdit, setPreviewInitialEdit] = useState(false);
  const [showNewFile, setShowNewFile] = useState(false);
  const [showNewFolder, setShowNewFolder] = useState(false);
  const [renameTarget, setRenameTarget] = useState<FileItem | null>(null);
  const [deleteTargets, setDeleteTargets] = useState<FileItem[] | null>(null);
  const [pickerState, setPickerState] = useState<{ mode: 'move' | 'copy'; paths: string[] } | null>(
    null
  );
  const [shareState, setShareState] = useState<{ open: boolean; item: FileItem | null }>({
    open: false,
    item: null,
  });
  const [showAdminModal, setShowAdminModal] = useState(false);
  const [showChangePassword, setShowChangePassword] = useState(false);
  const [conflictDialog, setConflictDialog] = useState<{
    operation: 'upload' | 'move' | 'copy';
    destination: string;
    conflicts: ConflictEntry[];
    resolve: (choice: ConflictChoice | null) => void;
  } | null>(null);

  const [uploads, setUploads] = useState<UploadTask[]>([]);
  const [isDragging, setIsDragging] = useState(false);
  const dragDepthRef = useRef(0);

  const [toasts, setToasts] = useState<ToastMessage[]>([]);
  const fileInputRef = useRef<HTMLInputElement>(null);
  const folderInputRef = useRef<HTMLInputElement>(null);
  const searchInputRef = useRef<HTMLInputElement>(null);

  const canWrite =
    scope !== 'shared_root' &&
    scope !== 'starred' &&
    scope !== 'recent' &&
    scope !== 'search' &&
    scope !== 'trash' &&
    scope !== 'storage' &&
    (permission === 'owner' || permission === 'editor');
  const canEditPreview =
    previewItem !== null &&
    (previewItem.permission === 'owner' ||
      previewItem.permission === 'editor' ||
      (previewItem.permission === undefined && permission === 'owner'));
  const appName = authMode.appName || 'Ferrodrive';

  useEffect(() => {
    document.title = appName;
  }, [appName]);

  const notify = useCallback((type: ToastMessage['type'], message: string) => {
    const id = `${Date.now()}-${Math.random()}`;
    setToasts((prev) => [...prev, { id, type, message }]);
    setTimeout(() => {
      setToasts((prev) => prev.filter((t) => t.id !== id));
    }, 3500);
  }, []);

  useEffect(() => {
    const safeTheme = sanitizeTheme(theme);
    applyTheme(safeTheme);
    localStorage.setItem('ferrodrive_theme', safeTheme);
    if (safeTheme === 'system') {
      const mq = window.matchMedia('(prefers-color-scheme: dark)');
      const handler = () => applyTheme('system');
      mq.addEventListener('change', handler);
      return () => mq.removeEventListener('change', handler);
    }
  }, [theme]);

  useEffect(() => {
    api
      .me()
      .then((res) => {
        setAuthMode(res.mode);
        if (res.authenticated && res.user) {
          setUser(res.user);
          if (res.user.preferences?.theme) {
            setTheme(sanitizeTheme(res.user.preferences.theme));
          }
          if (res.user.preferences?.viewMode) {
            setViewMode(sanitizeViewMode(res.user.preferences.viewMode));
          }
        }
      })
      .catch(() => {})
      .finally(() => setAuthLoading(false));
  }, []);

  const loadFiles = useCallback(
    async (pathToLoad = currentPath) => {
      if (!user) return;
      setLoadingFiles(true);
      try {
        const trimmedSearch = search.trim();
        let res;
        if (
          recursiveSearch &&
          trimmedSearch &&
          pathToLoad !== '/@shared' &&
          pathToLoad !== '/@trash' &&
          pathToLoad !== '/@storage'
        ) {
          const searchBase =
            pathToLoad === '/@starred' || pathToLoad === '/@recent' ? '/' : pathToLoad;
          const sres = await api.searchFiles(trimmedSearch, searchBase);
          setScope('search');
          setPermission('owner');
          setBreadcrumbs([
            { name: 'My Home', path: '/' },
            { name: `Search: "${sres.query}"`, path: searchBase },
          ]);
          setItems(sres.items);
          setStorage(sres.storage);
          return;
        }
        if (pathToLoad === '/@storage') {
          const sres = await api.getStorageMap('/', 1);
          setCurrentPath('/@storage');
          setScope('storage');
          setPermission('owner');
          setBreadcrumbs([
            { name: 'My Home', path: '/' },
            { name: 'Storage', path: '/@storage' },
          ]);
          setItems([]);
          setStorage(sres.quota);
          const url = new URL(window.location.href);
          url.searchParams.set('path', '/@storage');
          window.history.replaceState({}, '', url.toString());
          return;
        }
        if (pathToLoad === '/@trash') {
          const tres = await api.listTrash();
          const filteredTrash = trimmedSearch
            ? tres.items.filter((i) =>
                i.name.toLowerCase().includes(trimmedSearch.toLowerCase())
              )
            : tres.items;
          setCurrentPath(tres.path);
          setScope('trash');
          setPermission('owner');
          setBreadcrumbs(tres.breadcrumbs);
          setTrashItems(filteredTrash);
          setTrashRetentionDays(tres.retentionDays);
          setStorage(tres.storage);
          const url = new URL(window.location.href);
          url.searchParams.set('path', tres.path);
          window.history.replaceState({}, '', url.toString());
          return;
        }
        if (pathToLoad === '/@starred') {
          res = await api.listStarredFiles();
        } else if (pathToLoad === '/@recent') {
          res = await api.listRecentFiles();
        } else {
          res = await api.listFiles(pathToLoad, sort, order, trimmedSearch);
        }
        const filteredItems =
          trimmedSearch && (pathToLoad === '/@starred' || pathToLoad === '/@recent')
            ? res.items.filter((i) =>
                i.name.toLowerCase().includes(trimmedSearch.toLowerCase())
              )
            : res.items;
        setCurrentPath(res.path);
        setScope(res.scope || 'home');
        setPermission(res.permission || 'owner');
        setBreadcrumbs(res.breadcrumbs);
        setItems(filteredItems);
        setStorage(res.storage);
        const url = new URL(window.location.href);
        if (res.path === '/') {
          url.searchParams.delete('path');
        } else {
          url.searchParams.set('path', res.path);
        }
        window.history.replaceState({}, '', url.toString());
      } catch (err: any) {
        if (err?.status === 401) {
          setUser(null);
        } else {
          notify('error', err?.message || 'Failed to load directory');
        }
      } finally {
        setLoadingFiles(false);
      }
    },
    [user, currentPath, sort, order, search, recursiveSearch, notify]
  );

  useEffect(() => {
    if (!user) return;
    const t = setTimeout(() => {
      loadFiles(currentPath);
    }, search ? 180 : 0);
    return () => clearTimeout(t);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [user, currentPath, sort, order, search, recursiveSearch]);

  const handleToggleStar = useCallback(
    async (item: FileItem) => {
      const next = !item.starred;
      try {
        if (next) {
          await api.starFile(item.path);
          notify('success', `Starred "${item.name}"`);
        } else {
          await api.unstarFile(item.path);
          notify('info', `Removed "${item.name}" from Starred`);
        }
        setItems((prev) => {
          if (scope === 'starred' && !next) {
            return prev.filter((i) => i.path !== item.path);
          }
          return prev.map((i) => (i.path === item.path ? { ...i, starred: next } : i));
        });
      } catch (err: any) {
        notify('error', err?.message || 'Failed to update star');
      }
    },
    [scope, notify]
  );

  const handleToggleSidebarCollapse = useCallback(() => {
    setSidebarCollapsed((prev) => {
      const next = !prev;
      localStorage.setItem('ferrodrive_sidebar_collapsed', next ? '1' : '0');
      return next;
    });
  }, []);

  const navigate = useCallback((path: string) => {
    setSelectedPaths(new Set());
    setSelectedTrashIds(new Set());
    lastSelectedRef.current = null;
    setSearch('');
    setCurrentPath(path);
  }, []);

  const handleThemeChange = (next: ThemeMode) => {
    const safeNext = sanitizeTheme(next);
    setTheme(safeNext);
    api.updatePreferences({ theme: safeNext }).catch(() => {});
  };

  const handleViewModeChange = (next: ViewMode) => {
    const safeNext = sanitizeViewMode(next);
    setViewMode(safeNext);
    localStorage.setItem('ferrodrive_view', safeNext);
    api.updatePreferences({ viewMode: safeNext }).catch(() => {});
  };

  const handleSortChange = (field: SortField) => {
    if (sort === field) {
      setOrder((o) => (o === 'asc' ? 'desc' : 'asc'));
    } else {
      setSort(field);
      setOrder('asc');
    }
  };

  const selectedItems = useMemo(
    () => items.filter((i) => selectedPaths.has(i.path)),
    [items, selectedPaths]
  );

  const handleToggleSelect = useCallback(
    (path: string, event: React.MouseEvent) => {
      setSelectedPaths((prev) => {
        const next = new Set(prev);
        if (event.shiftKey && lastSelectedRef.current) {
          const idxs = items.map((i) => i.path);
          const a = idxs.indexOf(lastSelectedRef.current);
          const b = idxs.indexOf(path);
          if (a !== -1 && b !== -1) {
            const [start, end] = a < b ? [a, b] : [b, a];
            for (let k = start; k <= end; k++) next.add(idxs[k]);
            return next;
          }
        }
        if (
          event.ctrlKey ||
          event.metaKey ||
          (event.target as HTMLInputElement).type === 'checkbox'
        ) {
          if (next.has(path)) next.delete(path);
          else next.add(path);
        } else {
          if (next.size === 1 && next.has(path)) next.clear();
          else {
            next.clear();
            next.add(path);
          }
        }
        lastSelectedRef.current = path;
        return next;
      });
    },
    [items]
  );

  const handleToggleSelectAll = useCallback(() => {
    setSelectedPaths((prev) => {
      if (items.length > 0 && prev.size === items.length) return new Set();
      return new Set(items.map((i) => i.path));
    });
  }, [items]);

  const handleOpenItem = useCallback(
    (item: FileItem) => {
      if (item.isDir) {
        navigate(item.path);
      } else {
        setPreviewItem(item);
      }
    },
    [navigate]
  );

  const handleDownloadPaths = useCallback(
    async (targetItems: FileItem[]) => {
      if (targetItems.length === 0) return;
      if (targetItems.length === 1 && !targetItems[0].isDir) {
        window.location.href = api.downloadUrl(targetItems[0].path);
        return;
      }
      try {
        notify('info', 'Preparing ZIP download...');
        await api.downloadZip(targetItems.map((i) => i.path));
      } catch (err: any) {
        notify('error', err?.message || 'ZIP download failed');
      }
    },
    [notify]
  );

  const askConflictChoice = useCallback(
    (
      operation: 'upload' | 'move' | 'copy',
      destination: string,
      conflicts: ConflictEntry[]
    ): Promise<ConflictChoice | null> =>
      new Promise((resolve) => {
        setConflictDialog({
          operation,
          destination,
          conflicts,
          resolve: (choice) => {
            setConflictDialog(null);
            resolve(choice);
          },
        });
      }),
    []
  );

  const enqueueUploads = useCallback(
    async (entries: Array<{ file: File; relativePath?: string }>) => {
      if (entries.length === 0) return;
      if (!canWrite) {
        notify('error', 'Read-only access: cannot upload here');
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
            notify('info', `Skipped ${entries.length - filteredEntries.length} conflicting file(s)`);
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
          } catch (err: any) {
            if (err?.name === 'AbortError') {
              setUploads((prev) =>
                prev.map((t) => (t.id === task.id ? { ...t, status: 'cancelled' } : t))
              );
            } else {
              setUploads((prev) =>
                prev.map((t) =>
                  t.id === task.id
                    ? { ...t, status: 'error', error: err?.message || 'Failed' }
                    : t
                )
              );
            }
          }
        }
      };

      await Promise.all([worker(), worker()]);
      if (completedAny) {
        loadFiles(targetDir);
      }
    },
    [askConflictChoice, canWrite, currentPath, loadFiles, notify]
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

  useEffect(() => {
    if (!user) return;
    const onKeyDown = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement;
      const inInput =
        target.tagName === 'INPUT' ||
        target.tagName === 'TEXTAREA' ||
        target.isContentEditable;
      if (inInput) {
        if (e.key === 'Escape' && target === searchInputRef.current) {
          setSearch('');
          target.blur();
        }
        return;
      }

      if (
        previewItem ||
        showNewFile ||
        showNewFolder ||
        renameTarget ||
        deleteTargets ||
        permanentDeleteTrash ||
        confirmEmptyTrash ||
        pickerState ||
        shareState.open ||
        showAdminModal ||
        showChangePassword ||
        conflictDialog !== null
      ) {
        return;
      }

      if (e.key === '/' || ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k')) {
        e.preventDefault();
        if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
          setRecursiveSearch(true);
        }
        searchInputRef.current?.focus();
      } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'a') {
        e.preventDefault();
        setSelectedPaths(new Set(items.map((i) => i.path)));
      } else if (e.key === 'Escape') {
        setSelectedPaths(new Set());
        setContextMenu(null);
      } else if (e.key === 'Delete' && selectedItems.length > 0 && (canWrite || scope === 'shared_root')) {
        e.preventDefault();
        setDeleteTargets(selectedItems);
      } else if (e.key === 'F2' && selectedItems.length === 1 && canWrite) {
        e.preventDefault();
        setRenameTarget(selectedItems[0]);
      } else if (e.key === 'Enter' && selectedItems.length === 1) {
        e.preventDefault();
        handleOpenItem(selectedItems[0]);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [
    user,
    items,
    selectedItems,
    canWrite,
    scope,
    previewItem,
    showNewFile,
    showNewFolder,
    renameTarget,
    deleteTargets,
    permanentDeleteTrash,
    confirmEmptyTrash,
    pickerState,
    shareState.open,
    showAdminModal,
    showChangePassword,
    conflictDialog,
    handleOpenItem,
  ]);

  const previewableItems = useMemo(() => items.filter((i) => !i.isDir), [items]);
  const previewIndex = previewItem
    ? previewableItems.findIndex((i) => i.path === previewItem.path)
    : -1;

  const handleDropMove = useCallback(
    async (rawSources: string[], destination: string) => {
      if (scope !== 'home') return;
      const validSources = rawSources.filter((s) => !isInvalidDropTarget(s, destination));
      if (validSources.length === 0) return;

      const candidateNames = validSources
        .filter((p) => parentOfPath(p) !== destination)
        .map((p) => p.slice(p.lastIndexOf('/') + 1))
        .filter(Boolean);

      let conflictPolicy: ConflictStrategy = 'fail';
      try {
        if (candidateNames.length > 0) {
          const { conflicts } = await api.checkConflicts(destination, candidateNames);
          if (conflicts.length > 0) {
            const choice = await askConflictChoice('move', destination, conflicts);
            if (!choice) return;
            conflictPolicy = choice;
          }
        }
        const res = await api.move(validSources, destination, conflictPolicy);
        notify(
          'success',
          res.skipped
            ? `Moved ${res.moved} item(s), skipped ${res.skipped}`
            : `Moved ${res.moved} item(s)`
        );
        setSelectedPaths(new Set());
        await loadFiles(currentPath);
      } catch (err: unknown) {
        const msg = err instanceof Error ? err.message : 'Move failed';
        notify('error', msg);
      }
    },
    [askConflictChoice, currentPath, loadFiles, notify, scope]
  );

  if (authLoading) {
    return (
      <div className="min-h-screen flex items-center justify-center bg-zinc-50 dark:bg-zinc-950 text-zinc-500 gap-2">
        <Loader2 className="w-5 h-5 animate-spin" />
        Loading...
      </div>
    );
  }

  if (!user) {
    return (
      <LoginView
        onSuccess={(auth) => {
          setAuthMode(auth.mode);
          if (auth.user) {
            setUser(auth.user);
            if (auth.user.preferences?.theme) {
              setTheme(sanitizeTheme(auth.user.preferences.theme));
            }
            if (auth.user.preferences?.viewMode) {
              setViewMode(sanitizeViewMode(auth.user.preferences.viewMode));
            }
          }
        }}
      />
    );
  }

  return (
    <div
      className="min-h-screen flex flex-col bg-zinc-50 dark:bg-zinc-950 relative"
      onDragEnter={(e) => {
        if (!canWrite || isInternalDrag(e.dataTransfer) || !e.dataTransfer.types.includes('Files')) return;
        e.preventDefault();
        dragDepthRef.current++;
        setIsDragging(true);
      }}
      onDragOver={(e) => {
        if (!canWrite || isInternalDrag(e.dataTransfer) || !e.dataTransfer.types.includes('Files')) return;
        e.preventDefault();
      }}
      onDragLeave={(e) => {
        if (!canWrite || isInternalDrag(e.dataTransfer) || !e.dataTransfer.types.includes('Files')) return;
        e.preventDefault();
        dragDepthRef.current--;
        if (dragDepthRef.current <= 0) {
          dragDepthRef.current = 0;
          setIsDragging(false);
        }
      }}
      onDrop={async (e) => {
        if (!canWrite || isInternalDrag(e.dataTransfer) || !e.dataTransfer.types.includes('Files')) return;
        e.preventDefault();
        dragDepthRef.current = 0;
        setIsDragging(false);
        const dropped = await readDroppedEntries(e.dataTransfer);
        enqueueUploads(dropped);
      }}
    >
      <input
        ref={fileInputRef}
        type="file"
        multiple
        className="hidden"
        onChange={(e) => {
          const files = Array.from(e.target.files || []).map((file) => ({ file }));
          e.target.value = '';
          enqueueUploads(files);
        }}
      />
      <input
        ref={folderInputRef}
        type="file"
        multiple
        webkitdirectory=""
        className="hidden"
        onChange={(e) => {
          const files = Array.from(e.target.files || []).map((file) => ({
            file,
            relativePath: (file as any).webkitRelativePath || undefined,
          }));
          e.target.value = '';
          enqueueUploads(files);
        }}
      />

      {isDragging && (
        <div className="fixed inset-0 z-50 bg-blue-600/10 backdrop-blur-[2px] border-4 border-dashed border-blue-500 flex items-center justify-center pointer-events-none">
          <div className="rounded-2xl bg-white dark:bg-zinc-900 px-8 py-6 shadow-2xl flex flex-col items-center gap-2 border border-blue-200 dark:border-blue-800">
            <Upload className="w-10 h-10 text-blue-600 dark:text-blue-400" />
            <div className="text-base font-semibold">Drop files or folders to upload</div>
            <div className="text-xs text-zinc-500">Into {currentPath}</div>
          </div>
        </div>
      )}

      <TopBar
        appName={appName}
        user={user}
        canWrite={canWrite}
        search={search}
        onSearchChange={setSearch}
        recursiveSearch={recursiveSearch}
        onToggleRecursiveSearch={() => setRecursiveSearch((r) => !r)}
        searchInputRef={searchInputRef}
        viewMode={viewMode}
        onViewModeChange={handleViewModeChange}
        theme={theme}
        onThemeChange={handleThemeChange}
        onToggleMobileMenu={() => setMobileMenuOpen((o) => !o)}
        onGoHome={() => navigate('/')}
        onUploadFiles={() => fileInputRef.current?.click()}
        onUploadFolder={() => folderInputRef.current?.click()}
        onNewFile={() => setShowNewFile(true)}
        onNewFolder={() => setShowNewFolder(true)}
        onOpenAdmin={() => setShowAdminModal(true)}
        onOpenChangePassword={() => setShowChangePassword(true)}
        onLogout={async () => {
          await api.logout().catch(() => {});
          setUser(null);
          setItems([]);
          setSelectedPaths(new Set());
        }}
      />

      <div className="flex-1 flex min-h-0">
        <Sidebar
          scope={scope}
          collapsed={sidebarCollapsed}
          mobileOpen={mobileMenuOpen}
          storage={storage}
          onToggleCollapse={handleToggleSidebarCollapse}
          onCloseMobile={() => setMobileMenuOpen(false)}
          onNavigate={navigate}
          onOpenShares={() => setShareState({ open: true, item: null })}
        />

        <div className="flex-1 flex flex-col min-w-0 min-h-0">
          <BreadcrumbBar
            scope={scope}
            permission={permission}
            breadcrumbs={breadcrumbs}
            onNavigate={navigate}
            onRefresh={() => loadFiles(currentPath)}
            loading={loadingFiles}
            itemCount={scope === 'trash' ? trashItems.length : items.length}
            selectedCount={scope === 'trash' || scope === 'storage' ? 0 : selectedItems.length}
            onClearSelection={() => setSelectedPaths(new Set())}
            onDownloadSelected={() => handleDownloadPaths(selectedItems)}
            onShareSelected={() => {
              if (selectedItems[0]) setShareState({ open: true, item: selectedItems[0] });
            }}
            onMoveSelected={() =>
              setPickerState({ mode: 'move', paths: selectedItems.map((i) => i.path) })
            }
            onCopySelected={() =>
              setPickerState({ mode: 'copy', paths: selectedItems.map((i) => i.path) })
            }
            onRenameSelected={() => {
              if (selectedItems[0]) setRenameTarget(selectedItems[0]);
            }}
            onDeleteSelected={() => setDeleteTargets(selectedItems)}
            onDropMove={scope === 'home' ? handleDropMove : undefined}
          />

          <main
            className="flex-1 flex flex-col min-h-0"
            onClick={() => {
              if (contextMenu) setContextMenu(null);
            }}
            onContextMenu={(e) => {
              if (!canWrite) return;
              e.preventDefault();
              setContextMenu({ x: e.clientX, y: e.clientY, item: null });
            }}
          >
            {scope === 'storage' ? (
              <StorageView
                storage={storage}
                onNavigate={navigate}
                onOpenTrash={() => navigate('/@trash')}
                onRefreshStorage={() => {
                  api
                    .getStorageMap('/', 1)
                    .then((res) => setStorage(res.quota))
                    .catch(() => {});
                }}
                onNotify={notify}
              />
            ) : scope === 'trash' ? (
              <TrashView
                items={trashItems}
                retentionDays={trashRetentionDays}
                selectedIds={selectedTrashIds}
                onToggleSelect={(id) =>
                  setSelectedTrashIds((prev) => {
                    const next = new Set(prev);
                    if (next.has(id)) next.delete(id);
                    else next.add(id);
                    return next;
                  })
                }
                onToggleSelectAll={() =>
                  setSelectedTrashIds((prev) =>
                    trashItems.length > 0 && prev.size === trashItems.length
                      ? new Set()
                      : new Set(trashItems.map((i) => i.id))
                  )
                }
                onRestore={async (ids) => {
                  try {
                    const res = await api.restoreTrash(ids);
                    setSelectedTrashIds(new Set());
                    notify('success', `Restored ${res.restored} item(s)`);
                    await loadFiles('/@trash');
                  } catch (err: any) {
                    notify('error', err?.message || 'Restore failed');
                  }
                }}
                onDeleteForever={(targets) => setPermanentDeleteTrash(targets)}
                onEmptyTrash={() => setConfirmEmptyTrash(true)}
              />
            ) : loadingFiles && items.length === 0 ? (
              <div className="flex-1 flex items-center justify-center py-20 text-zinc-500 text-sm gap-2">
                <Loader2 className="w-5 h-5 animate-spin" />
                Loading files...
              </div>
            ) : items.length === 0 ? (
              <div className="flex-1 flex flex-col items-center justify-center py-24 px-4 text-center">
                <div className="w-16 h-16 rounded-2xl bg-zinc-200/70 dark:bg-zinc-800/80 flex items-center justify-center mb-4">
                  <FolderOpen className="w-8 h-8 text-zinc-400" />
                </div>
                <h2 className="text-base font-medium text-zinc-700 dark:text-zinc-300">
                  {search
                    ? 'No matching files found'
                    : scope === 'shared_root'
                    ? 'Nothing shared with you yet'
                    : scope === 'starred'
                    ? 'No starred items yet'
                    : scope === 'recent'
                    ? 'No recent files yet'
                    : 'This folder is empty'}
                </h2>
                <p className="text-xs text-zinc-500 dark:text-zinc-400 mt-1.5 max-w-xs">
                  {search
                    ? 'Try clearing your filter keyword.'
                    : scope === 'shared_root'
                    ? 'When other users grant you access to files or folders, they will appear here.'
                    : scope === 'starred'
                    ? 'Click the star icon on any file or folder in My Home to pin it here.'
                    : scope === 'recent'
                    ? 'Files you upload or modify will appear here.'
                    : canWrite
                    ? 'Drag and drop files here, or click Upload to add files to this directory.'
                    : 'This shared folder has no items.'}
                </p>
                {!search && canWrite && (
                  <div className="mt-5 flex items-center gap-2">
                    <button
                      onClick={() => fileInputRef.current?.click()}
                      className="h-9 px-4 rounded-lg bg-blue-600 hover:bg-blue-700 text-white text-sm font-medium flex items-center gap-1.5"
                    >
                      <Upload className="w-4 h-4" />
                      Upload files
                    </button>
                    <button
                      onClick={() => setShowNewFile(true)}
                      className="h-9 px-4 rounded-lg border border-zinc-300 dark:border-zinc-700 hover:bg-zinc-100 dark:hover:bg-zinc-800 text-sm font-medium"
                    >
                      New File
                    </button>
                    <button
                      onClick={() => setShowNewFolder(true)}
                      className="h-9 px-4 rounded-lg border border-zinc-300 dark:border-zinc-700 hover:bg-zinc-100 dark:hover:bg-zinc-800 text-sm font-medium"
                    >
                      New Folder
                    </button>
                  </div>
                )}
              </div>
            ) : viewMode === 'list' ? (
              <FileListView
                items={items}
                selectedPaths={selectedPaths}
                sort={sort}
                order={order}
                onSortChange={handleSortChange}
                onToggleSelect={handleToggleSelect}
                onToggleSelectAll={handleToggleSelectAll}
                onOpenItem={handleOpenItem}
                onDownloadItem={(item) => handleDownloadPaths([item])}
                onShareItem={(item) => setShareState({ open: true, item })}
                onToggleStar={handleToggleStar}
                showParentPath={scope === 'search' || scope === 'recent' || scope === 'starred'}
                onContextMenu={(e, item) => {
                  e.preventDefault();
                  e.stopPropagation();
                  if (!selectedPaths.has(item.path)) {
                    setSelectedPaths(new Set([item.path]));
                  }
                  setContextMenu({ x: e.clientX, y: e.clientY, item });
                }}
                readOnly={false}
                canMove={scope === 'home'}
                onDropMove={handleDropMove}
              />
            ) : (
              <FileGridView
                items={items}
                selectedPaths={selectedPaths}
                onToggleSelect={handleToggleSelect}
                onOpenItem={handleOpenItem}
                onToggleStar={handleToggleStar}
                showParentPath={scope === 'search' || scope === 'recent' || scope === 'starred'}
                canMove={scope === 'home'}
                onDropMove={handleDropMove}
                onContextMenu={(e, item) => {
                  e.preventDefault();
                  e.stopPropagation();
                  if (!selectedPaths.has(item.path)) {
                    setSelectedPaths(new Set([item.path]));
                  }
                  setContextMenu({ x: e.clientX, y: e.clientY, item });
                }}
              />
            )}
          </main>
        </div>
      </div>

      <ContextMenu
        menu={contextMenu}
        selectedCount={selectedItems.length}
        onClose={() => setContextMenu(null)}
        onOpen={handleOpenItem}
        onDownload={() => handleDownloadPaths(selectedItems)}
        onShare={(item) => setShareState({ open: true, item })}
        onToggleStar={handleToggleStar}
        onRename={(item) => setRenameTarget(item)}
        onMove={() =>
          setPickerState({ mode: 'move', paths: selectedItems.map((i) => i.path) })
        }
        onCopy={() =>
          setPickerState({ mode: 'copy', paths: selectedItems.map((i) => i.path) })
        }
        onDelete={() => setDeleteTargets(selectedItems)}
        onNewFile={() => setShowNewFile(true)}
        onNewFolder={() => setShowNewFolder(true)}
        onUploadFiles={() => fileInputRef.current?.click()}
      />

      {previewItem && (
        <PreviewModal
          item={previewItem}
          previewUrl={api.previewUrl(previewItem.path)}
          downloadUrl={api.downloadUrl(previewItem.path)}
          fetchText={() => api.fetchPreviewText(previewItem.path)}
          canEdit={canEditPreview}
          initialEditing={previewInitialEdit}
          onSave={async (content) => {
            const saved = await api.saveFileContent(previewItem.path, content);
            setPreviewInitialEdit(false);
            setItems((prev) =>
              prev.map((i) =>
                i.path === previewItem.path
                  ? { ...i, size: saved.size, modifiedAt: saved.modifiedAt }
                  : i
              )
            );
            setPreviewItem((prev) =>
              prev && prev.path === previewItem.path
                ? { ...prev, size: saved.size, modifiedAt: saved.modifiedAt }
                : prev
            );
            notify('success', `Saved "${previewItem.name}"`);
          }}
          onClose={() => {
            setPreviewInitialEdit(false);
            setPreviewItem(null);
          }}
          onPrev={
            previewIndex > 0
              ? () => {
                  setPreviewInitialEdit(false);
                  setPreviewItem(previewableItems[previewIndex - 1]);
                }
              : undefined
          }
          onNext={
            previewIndex !== -1 && previewIndex < previewableItems.length - 1
              ? () => {
                  setPreviewInitialEdit(false);
                  setPreviewItem(previewableItems[previewIndex + 1]);
                }
              : undefined
          }
        />
      )}

      {showNewFile && (
        <TextPromptModal
          title="Create New File"
          label="File name"
          initialValue="notes.md"
          placeholder="notes.md"
          submitLabel="Create"
          quickExtensions={['.md', '.txt', '.json', '.yaml']}
          onSubmit={async (name) => {
            const created = await api.createFile(currentPath, name, '');
            notify('success', `Created "${created.name}"`);
            await loadFiles(currentPath);
            if (created.category === 'text') {
              setPreviewInitialEdit(true);
              setPreviewItem(created);
            }
          }}
          onClose={() => setShowNewFile(false)}
        />
      )}

      {showNewFolder && (
        <TextPromptModal
          title="Create New Folder"
          label="Folder name"
          placeholder="Untitled folder"
          submitLabel="Create"
          onSubmit={async (name) => {
            await api.mkdir(currentPath, name);
            notify('success', `Created folder "${name}"`);
            await loadFiles(currentPath);
          }}
          onClose={() => setShowNewFolder(false)}
        />
      )}

      {renameTarget && (
        <TextPromptModal
          title="Rename"
          label="New name"
          initialValue={renameTarget.name}
          submitLabel="Rename"
          onSubmit={async (newName) => {
            if (newName === renameTarget.name) return;
            await api.rename(renameTarget.path, newName);
            setSelectedPaths(new Set());
            notify('success', `Renamed to "${newName}"`);
            await loadFiles(currentPath);
          }}
          onClose={() => setRenameTarget(null)}
        />
      )}

      {deleteTargets && (
        <ConfirmDeleteModal
          names={deleteTargets.map((i) => i.name)}
          mode={scope === 'shared_root' ? 'leave-share' : 'trash'}
          onConfirm={async () => {
            await api.deleteFiles(deleteTargets.map((i) => i.path));
            setSelectedPaths(new Set());
            notify(
              'success',
              scope === 'shared_root'
                ? `Removed ${deleteTargets.length} shared item(s)`
                : `Moved ${deleteTargets.length} item(s) to Trash`
            );
            await loadFiles(currentPath);
          }}
          onClose={() => setDeleteTargets(null)}
        />
      )}

      {permanentDeleteTrash && (
        <ConfirmDeleteModal
          names={permanentDeleteTrash.map((i) => i.name)}
          mode="permanent"
          onConfirm={async () => {
            await api.deleteTrashPermanently(permanentDeleteTrash.map((i) => i.id));
            setSelectedTrashIds(new Set());
            notify('success', `Permanently deleted ${permanentDeleteTrash.length} item(s)`);
            await loadFiles('/@trash');
          }}
          onClose={() => setPermanentDeleteTrash(null)}
        />
      )}

      {confirmEmptyTrash && (
        <ConfirmDeleteModal
          names={trashItems.map((i) => i.name)}
          mode="permanent"
          title={`Empty Trash (${trashItems.length} items)?`}
          description="All items in Trash will be permanently deleted from disk. This cannot be undone."
          confirmLabel="Empty Trash"
          onConfirm={async () => {
            await api.emptyTrash();
            setSelectedTrashIds(new Set());
            notify('success', 'Trash emptied');
            await loadFiles('/@trash');
          }}
          onClose={() => setConfirmEmptyTrash(false)}
        />
      )}

      {pickerState && (
        <FolderPickerModal
          mode={pickerState.mode}
          initialPath={scope === 'home' ? currentPath : '/'}
          sourcePaths={pickerState.paths}
          onConfirm={async (destination) => {
            const candidateNames = pickerState.paths
              .filter((p) => {
                if (pickerState.mode !== 'move') return true;
                const parent = p.slice(0, p.lastIndexOf('/')) || '/';
                return parent !== destination;
              })
              .map((p) => p.slice(p.lastIndexOf('/') + 1))
              .filter(Boolean);

            let conflictPolicy: ConflictStrategy =
              pickerState.mode === 'move' ? 'fail' : 'keep_both';
            if (candidateNames.length > 0) {
              const { conflicts } = await api.checkConflicts(destination, candidateNames);
              if (conflicts.length > 0) {
                const choice = await askConflictChoice(pickerState.mode, destination, conflicts);
                if (!choice) return;
                conflictPolicy = choice;
              }
            }

            if (pickerState.mode === 'move') {
              const res = await api.move(pickerState.paths, destination, conflictPolicy);
              notify(
                'success',
                res.skipped
                  ? `Moved ${res.moved} item(s), skipped ${res.skipped}`
                  : `Moved ${res.moved} item(s)`
              );
            } else {
              const res = await api.copy(pickerState.paths, destination, conflictPolicy);
              notify(
                'success',
                res.skipped
                  ? `Copied ${res.copied} item(s), skipped ${res.skipped}`
                  : `Copied ${res.copied} item(s) to My Home`
              );
            }
            setSelectedPaths(new Set());
            await loadFiles(currentPath);
          }}
          onClose={() => setPickerState(null)}
        />
      )}

      {conflictDialog && (
        <ConflictModal
          operation={conflictDialog.operation}
          destination={conflictDialog.destination}
          conflicts={conflictDialog.conflicts}
          onResolve={conflictDialog.resolve}
          onCancel={() => conflictDialog.resolve(null)}
        />
      )}

      {shareState.open && (
        <ShareModal
          targetItem={shareState.item}
          allowPublicShares={authMode.allowPublicShares !== false}
          onClose={() => setShareState({ open: false, item: null })}
          onNotify={notify}
        />
      )}

      {showAdminModal && (
        <AdminSettingsModal
          currentUserId={user.id}
          onClose={() => setShowAdminModal(false)}
          onNotify={notify}
          onSettingsChanged={(settings) => {
            setAuthMode((prev) => ({
              ...prev,
              appName: settings.appName,
              localEnabled: settings.localAuthEnabled,
              allowPublicShares: settings.allowPublicShares,
            }));
          }}
        />
      )}

      {showChangePassword && (
        <ChangePasswordModal
          onClose={() => setShowChangePassword(false)}
          onNotify={notify}
        />
      )}

      <UploadTray
        tasks={uploads}
        onCancel={handleCancelUpload}
        onDismiss={() => setUploads([])}
      />

      <div className="fixed bottom-4 left-4 z-50 flex flex-col gap-2 pointer-events-none">
        {toasts.map((t) => (
          <div
            key={t.id}
            className={`pointer-events-auto flex items-center gap-2 px-3.5 py-2.5 rounded-xl shadow-lg text-xs font-medium border ${
              t.type === 'success'
                ? 'bg-emerald-600 text-white border-emerald-500'
                : t.type === 'error'
                ? 'bg-red-600 text-white border-red-500'
                : 'bg-zinc-900 text-white border-zinc-700'
            }`}
          >
            {t.type === 'success' && <CheckCircle2 className="w-4 h-4 shrink-0" />}
            {t.type === 'error' && <AlertCircle className="w-4 h-4 shrink-0" />}
            {t.type === 'info' && <Info className="w-4 h-4 shrink-0" />}
            <span>{t.message}</span>
          </div>
        ))}
      </div>
    </div>
  );
}
