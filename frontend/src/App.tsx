import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  FolderOpen,
  Loader2,
  Upload,
} from 'lucide-react';
import { api } from './api';
import { ToastStack } from './components/ToastStack';
import { useUploadQueue } from './hooks/useUploadQueue';
import { readDroppedEntries } from './utils/dropEntries';
import { applyTheme, sanitizeTheme, sanitizeViewMode } from './utils/theme';
import {
  buildBrowserPath,
  parseBrowserLocation,
  syncBrowserUrl,
  type AdminTab,
  type SharesTab,
} from './utils/routes';
import { AdminView } from './components/AdminView';
import { AppPasswordsModal } from './components/AppPasswordsModal';
import { BreadcrumbBar } from './components/BreadcrumbBar';
import { ChangePasswordModal } from './components/ChangePasswordModal';
import { ConflictModal, type ConflictChoice } from './components/ConflictModal';
import { ContextMenu, type ContextMenuState } from './components/ContextMenu';
import { ConfirmDeleteModal, TextPromptModal } from './components/DialogModals';
import { DetailsPanel } from './components/DetailsPanel';
import { FileGridView } from './components/FileGridView';
import { isInternalDrag, isInvalidDropTarget, parentOfPath } from './utils/dragMove';
import { FileListView } from './components/FileListView';
import { FolderPickerModal } from './components/FolderPickerModal';
import { LoginView } from './components/LoginView';
import { PreviewModal } from './components/PreviewModal';
import { PublicShareView } from './components/PublicShareView';
import { ShareModal } from './components/ShareModal';
import { SharesView } from './components/SharesView';
import { Sidebar } from './components/Sidebar';
import { TopBar } from './components/TopBar';
import { StorageView } from './components/StorageView';
import { TrashView } from './components/TrashView';
import { UploadTray } from './components/UploadTray';
import { UserSessionsModal } from './components/UserSessionsModal';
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
  UserProfile,
  ViewMode,
} from './types';

export default function App() {
  const shareMatch = window.location.pathname.match(/^\/s\/([^/]+)/);
  if (shareMatch) {
    let token = shareMatch[1];
    try {
      token = decodeURIComponent(shareMatch[1]);
    } catch {
      // Keep raw segment if malformed percent-encoding is visited
    }
    return <PublicShareRoute token={token} />;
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
  });

  const [theme, setTheme] = useState<ThemeMode>(() =>
    sanitizeTheme(localStorage.getItem('ferrodrive_theme'))
  );
  const [viewMode, setViewMode] = useState<ViewMode>(() =>
    sanitizeViewMode(localStorage.getItem('ferrodrive_view'))
  );

  const initialRoute = useMemo(
    () => parseBrowserLocation(window.location.pathname),
    []
  );
  const [currentPath, setCurrentPath] = useState(initialRoute.virtualPath);
  const currentPathRef = useRef(initialRoute.virtualPath);
  const lastGoodPathRef = useRef(initialRoute.virtualPath);
  const [adminTab, setAdminTab] = useState<AdminTab>(initialRoute.adminTab);
  const [sharesTab, setSharesTab] = useState<SharesTab>(initialRoute.sharesTab);
  const adminTabRef = useRef<AdminTab>(initialRoute.adminTab);
  const sharesTabRef = useRef<SharesTab>(initialRoute.sharesTab);
  const loadSeqRef = useRef(0);
  const loadAbortRef = useRef<AbortController | null>(null);
  const storageRef = useRef<StorageInfo | null>(null);
  useEffect(() => {
    currentPathRef.current = currentPath;
  }, [currentPath]);
  useEffect(() => {
    adminTabRef.current = adminTab;
  }, [adminTab]);
  useEffect(() => {
    sharesTabRef.current = sharesTab;
  }, [sharesTab]);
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
  useEffect(() => {
    storageRef.current = storage;
  }, [storage]);
  const [loadingFiles, setLoadingFiles] = useState(false);

  const [sort, setSort] = useState<SortField>('name');
  const [order, setOrder] = useState<SortOrder>('asc');
  const [search, setSearch] = useState('');
  const [recursiveSearch, setRecursiveSearch] = useState(false);
  const [contentSearch, setContentSearch] = useState(false);
  const [sidebarCollapsed, setSidebarCollapsed] = useState(
    () => localStorage.getItem('ferrodrive_sidebar_collapsed') === '1'
  );
  const [detailsOpen, setDetailsOpen] = useState(
    () => localStorage.getItem('ferrodrive_details_open') === '1'
  );
  const [detailsRefreshKey, setDetailsRefreshKey] = useState(0);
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
  const [shareTarget, setShareTarget] = useState<FileItem | null>(null);
  const [showAppPasswords, setShowAppPasswords] = useState(false);
  const [showSessions, setShowSessions] = useState(false);
  const [showChangePassword, setShowChangePassword] = useState(false);
  const [conflictDialog, setConflictDialog] = useState<{
    operation: 'upload' | 'move' | 'copy';
    destination: string;
    conflicts: ConflictEntry[];
    resolve: (choice: ConflictChoice | null) => void;
  } | null>(null);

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
    scope !== 'admin' &&
    scope !== 'shares' &&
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
        if (res.mode) setAuthMode(res.mode);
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

  const refreshStorageQuota = useCallback(() => {
    api
      .getStorageMap('/', 1)
      .then((sres) => setStorage(sres.quota))
      .catch(() => {});
  }, []);

  const loadFiles = useCallback(
    async (pathToLoad = currentPath) => {
      if (!user) return;
      loadAbortRef.current?.abort();
      const controller = new AbortController();
      loadAbortRef.current = controller;
      const seq = ++loadSeqRef.current;

      setLoadingFiles(true);
      try {
        const trimmedSearch = search.trim();
        let res;
        const canRecursiveSearch =
          pathToLoad === '/' ||
          !pathToLoad.startsWith('/@') ||
          pathToLoad.startsWith('/@shared/');
        if (recursiveSearch && trimmedSearch && canRecursiveSearch) {
          const sres = await api.searchFiles(
            trimmedSearch,
            pathToLoad,
            100,
            contentSearch,
            controller.signal
          );
          if (seq !== loadSeqRef.current) return;
          setScope('search');
          setPermission('owner');
          setBreadcrumbs([
            { name: 'My Home', path: '/' },
            { name: `Search: "${sres.query}"`, path: pathToLoad },
          ]);
          setItems(sres.items);
          setStorage(sres.storage);
          return;
        }
        if (pathToLoad === '/@admin') {
          if (user.role !== 'admin') {
            notify('error', 'Administrator access required');
            setCurrentPath('/');
            lastGoodPathRef.current = '/';
            syncBrowserUrl('/', 'replace');
            return;
          }
          setCurrentPath('/@admin');
          lastGoodPathRef.current = '/@admin';
          setScope('admin');
          setPermission('owner');
          setBreadcrumbs([
            { name: 'My Home', path: '/' },
            { name: 'Admin', path: '/@admin' },
          ]);
          setItems([]);
          if (!storageRef.current) {
            refreshStorageQuota();
          }
          syncBrowserUrl(
            buildBrowserPath('/@admin', { adminTab: adminTabRef.current }),
            'replace'
          );
          return;
        }
        if (pathToLoad === '/@shares') {
          setCurrentPath('/@shares');
          lastGoodPathRef.current = '/@shares';
          setScope('shares');
          setPermission('owner');
          setBreadcrumbs([
            { name: 'My Home', path: '/' },
            { name: 'Share Links', path: '/@shares' },
          ]);
          setItems([]);
          if (!storageRef.current) {
            refreshStorageQuota();
          }
          syncBrowserUrl(
            buildBrowserPath('/@shares', { sharesTab: sharesTabRef.current }),
            'replace'
          );
          return;
        }
        if (pathToLoad === '/@storage') {
          const sres = await api.getStorageMap('/', 1, controller.signal);
          if (seq !== loadSeqRef.current) return;
          setCurrentPath('/@storage');
          lastGoodPathRef.current = '/@storage';
          setScope('storage');
          setPermission('owner');
          setBreadcrumbs([
            { name: 'My Home', path: '/' },
            { name: 'Storage', path: '/@storage' },
          ]);
          setItems([]);
          setStorage(sres.quota);
          syncBrowserUrl(buildBrowserPath('/@storage'), 'replace');
          return;
        }
        if (pathToLoad === '/@trash') {
          const tres = await api.listTrash(controller.signal);
          if (seq !== loadSeqRef.current) return;
          const filteredTrash = trimmedSearch
            ? tres.items.filter((i) =>
                i.name.toLowerCase().includes(trimmedSearch.toLowerCase())
              )
            : tres.items;
          setCurrentPath(tres.path);
          lastGoodPathRef.current = tres.path;
          setScope('trash');
          setPermission('owner');
          setBreadcrumbs(tres.breadcrumbs);
          setItems([]);
          setTrashItems(filteredTrash);
          setTrashRetentionDays(tres.retentionDays);
          setStorage(tres.storage);
          syncBrowserUrl(buildBrowserPath(tres.path), 'replace');
          return;
        }
        if (pathToLoad === '/@starred') {
          res = await api.listStarredFiles(controller.signal);
        } else if (pathToLoad === '/@recent') {
          res = await api.listRecentFiles(50, controller.signal);
        } else {
          res = await api.listFiles(pathToLoad, sort, order, trimmedSearch, controller.signal);
        }
        if (seq !== loadSeqRef.current) return;
        const filteredItems =
          trimmedSearch && (pathToLoad === '/@starred' || pathToLoad === '/@recent')
            ? res.items.filter((i) =>
                i.name.toLowerCase().includes(trimmedSearch.toLowerCase())
              )
            : res.items;
        setCurrentPath(res.path);
        lastGoodPathRef.current = res.path;
        setScope(res.scope || 'home');
        setPermission(res.permission || 'owner');
        setBreadcrumbs(res.breadcrumbs);
        setItems(filteredItems);
        setStorage(res.storage);
        syncBrowserUrl(buildBrowserPath(res.path), 'replace');
      } catch (err: unknown) {
        if (controller.signal.aborted || seq !== loadSeqRef.current) return;
        const status =
          err && typeof err === 'object' && 'status' in err
            ? (err as { status?: number }).status
            : undefined;
        if (status === 401) {
          setUser(null);
          setItems([]);
          setSelectedPaths(new Set());
          setCurrentPath('/');
          lastGoodPathRef.current = '/';
          syncBrowserUrl('/', 'replace');
        } else {
          const msg = err instanceof Error ? err.message : 'Failed to load directory';
          notify('error', msg);
          if (pathToLoad !== lastGoodPathRef.current) {
            const fallback = lastGoodPathRef.current || '/';
            setCurrentPath(fallback);
            syncBrowserUrl(
              buildBrowserPath(fallback, {
                adminTab: adminTabRef.current,
                sharesTab: sharesTabRef.current,
              }),
              'replace'
            );
          }
        }
      } finally {
        if (seq === loadSeqRef.current) setLoadingFiles(false);
      }
    },
    [user, currentPath, sort, order, search, recursiveSearch, contentSearch, notify, refreshStorageQuota]
  );

  useEffect(() => {
    if (!user) return;
    const t = setTimeout(() => {
      loadFiles(currentPath);
    }, search ? 180 : 0);
    return () => clearTimeout(t);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [user, currentPath, sort, order, search, recursiveSearch, contentSearch]);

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
        setDetailsRefreshKey((k) => k + 1);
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

  const handleToggleDetails = useCallback(() => {
    setDetailsOpen((prev) => {
      const next = !prev;
      localStorage.setItem('ferrodrive_details_open', next ? '1' : '0');
      return next;
    });
  }, []);

  const navigate = useCallback((path: string) => {
    setSelectedPaths(new Set());
    setSelectedTrashIds(new Set());
    lastSelectedRef.current = null;
    setSearch('');
    const nextAdminTab: AdminTab = 'idp';
    const nextSharesTab: SharesTab = 'public';
    if (path === '/@admin') {
      setAdminTab(nextAdminTab);
      adminTabRef.current = nextAdminTab;
    } else if (path === '/@shares') {
      setSharesTab(nextSharesTab);
      sharesTabRef.current = nextSharesTab;
    }
    syncBrowserUrl(
      buildBrowserPath(path, { adminTab: nextAdminTab, sharesTab: nextSharesTab }),
      'push'
    );
    setCurrentPath(path);
  }, []);

  const handleAdminTabChange = useCallback((next: AdminTab) => {
    setAdminTab(next);
    adminTabRef.current = next;
    syncBrowserUrl(buildBrowserPath('/@admin', { adminTab: next }), 'push');
  }, []);

  const handleSharesTabChange = useCallback((next: SharesTab) => {
    setSharesTab(next);
    sharesTabRef.current = next;
    syncBrowserUrl(buildBrowserPath('/@shares', { sharesTab: next }), 'push');
  }, []);

  useEffect(() => {
    const onPopState = () => {
      const parsed = parseBrowserLocation(window.location.pathname);
      setSelectedPaths(new Set());
      setSelectedTrashIds(new Set());
      lastSelectedRef.current = null;
      setSearch('');
      setAdminTab(parsed.adminTab);
      adminTabRef.current = parsed.adminTab;
      setSharesTab(parsed.sharesTab);
      sharesTabRef.current = parsed.sharesTab;
      setCurrentPath(parsed.virtualPath);
    };
    window.addEventListener('popstate', onPopState);
    return () => window.removeEventListener('popstate', onPopState);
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

  const { uploads, enqueueUploads, handleCancelUpload, clearUploads } = useUploadQueue({
    canWrite,
    currentPath,
    currentPathRef,
    askConflictChoice,
    loadFiles,
    onRefreshStorage: refreshStorageQuota,
    notify,
  });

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
        shareTarget !== null ||
        showAppPasswords ||
        showSessions ||
        showChangePassword ||
        conflictDialog !== null
      ) {
        return;
      }

      const isNonFilePage = scope === 'admin' || scope === 'shares' || scope === 'storage';
      if (e.key === '/' || ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k')) {
        if (isNonFilePage) return;
        e.preventDefault();
        if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k' && scope === 'home') {
          setRecursiveSearch(true);
        }
        searchInputRef.current?.focus();
      } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'a') {
        if (isNonFilePage) return;
        e.preventDefault();
        if (scope === 'trash') {
          setSelectedTrashIds(new Set(trashItems.map((i) => i.id)));
        } else {
          setSelectedPaths(new Set(items.map((i) => i.path)));
        }
      } else if (e.key === 'Escape') {
        setSelectedPaths(new Set());
        setSelectedTrashIds(new Set());
        setContextMenu(null);
      } else if (e.key === 'Delete' && selectedItems.length > 0 && (canWrite || scope === 'shared_root')) {
        e.preventDefault();
        setDeleteTargets(selectedItems);
      } else if (e.key === 'F2' && selectedItems.length === 1 && canWrite) {
        e.preventDefault();
        setRenameTarget(selectedItems[0]);
      } else if (e.key === 'Enter' && selectedItems.length === 1 && scope !== 'trash' && !isNonFilePage) {
        e.preventDefault();
        handleOpenItem(selectedItems[0]);
      } else if (e.altKey && e.key.toLowerCase() === 'i' && scope !== 'trash' && !isNonFilePage) {
        e.preventDefault();
        handleToggleDetails();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [
    user,
    items,
    trashItems,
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
    shareTarget,
    showAppPasswords,
    showSessions,
    showChangePassword,
    conflictDialog,
    handleOpenItem,
    handleToggleDetails,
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
      className="h-dvh overflow-hidden flex flex-col bg-zinc-50 dark:bg-zinc-950 relative"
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
        scope={scope}
        user={user}
        canWrite={canWrite}
        search={search}
        onSearchChange={setSearch}
        recursiveSearch={recursiveSearch}
        onToggleRecursiveSearch={() => setRecursiveSearch((r) => !r)}
        contentSearch={contentSearch}
        onToggleContentSearch={() => setContentSearch((c) => !c)}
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
        onOpenAdmin={() => navigate('/@admin')}
        onOpenAppPasswords={() => setShowAppPasswords(true)}
        onOpenSessions={() => setShowSessions(true)}
        onOpenChangePassword={() => setShowChangePassword(true)}
        onLogout={async () => {
          await api.logout().catch(() => {});
          setUser(null);
          setItems([]);
          setSelectedPaths(new Set());
          setCurrentPath('/');
          setAdminTab('idp');
          setSharesTab('public');
          syncBrowserUrl('/', 'replace');
        }}
      />

      <div className="flex-1 flex min-h-0 overflow-hidden">
        <Sidebar
          scope={scope}
          collapsed={sidebarCollapsed}
          mobileOpen={mobileMenuOpen}
          isAdmin={user.role === 'admin'}
          storage={storage}
          onToggleCollapse={handleToggleSidebarCollapse}
          onCloseMobile={() => setMobileMenuOpen(false)}
          onNavigate={navigate}
        />

        <div className="flex-1 flex flex-col min-w-0 min-h-0 overflow-hidden">
          {scope !== 'storage' && scope !== 'admin' && scope !== 'shares' && (
            <BreadcrumbBar
              scope={scope}
              permission={permission}
              breadcrumbs={breadcrumbs}
              onNavigate={navigate}
              onRefresh={() => loadFiles(currentPath)}
              loading={loadingFiles}
              itemCount={scope === 'trash' ? trashItems.length : items.length}
              selectedCount={scope === 'trash' ? 0 : selectedItems.length}
              onClearSelection={() => setSelectedPaths(new Set())}
              onDownloadSelected={() => handleDownloadPaths(selectedItems)}
              onShareSelected={() => {
                if (selectedItems[0]) setShareTarget(selectedItems[0]);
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
              showDetailsToggle={scope !== 'trash'}
              detailsOpen={detailsOpen}
              onToggleDetails={handleToggleDetails}
            />
          )}

          <div className="flex-1 flex min-h-0 overflow-hidden">
          <main
            className="flex-1 flex flex-col min-h-0 overflow-y-auto"
            onClick={() => {
              if (contextMenu) setContextMenu(null);
            }}
            onContextMenu={(e) => {
              if (!canWrite) return;
              e.preventDefault();
              setContextMenu({ x: e.clientX, y: e.clientY, item: null });
            }}
          >
            {scope === 'admin' ? (
              <AdminView
                currentUserId={user.id}
                activeTab={adminTab}
                onTabChange={handleAdminTabChange}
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
            ) : scope === 'shares' ? (
              <SharesView
                allowPublicShares={authMode.allowPublicShares !== false}
                activeTab={sharesTab}
                onTabChange={handleSharesTabChange}
                onNavigate={navigate}
                onNotify={notify}
              />
            ) : scope === 'storage' ? (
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
                    ? 'Drag and drop files or folders here, or use Upload / New in the toolbar above.'
                    : 'This shared folder has no items.'}
                </p>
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
                onShareItem={(item) => setShareTarget(item)}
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
                canShare={scope === 'home'}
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
          {scope !== 'trash' && scope !== 'storage' && scope !== 'admin' && scope !== 'shares' && (
            <DetailsPanel
              open={detailsOpen}
              targetPath={
                selectedItems.length === 1
                  ? selectedItems[0].path
                  : selectedItems.length === 0 && (scope === 'home' || scope === 'shared_item')
                  ? currentPath
                  : null
              }
              selectedItems={selectedItems}
              refreshKey={detailsRefreshKey}
              canWrite={canWrite}
              onClose={() => {
                setDetailsOpen(false);
                localStorage.setItem('ferrodrive_details_open', '0');
              }}
              onNavigate={navigate}
              onOpenItem={handleOpenItem}
              onDownload={handleDownloadPaths}
              onShare={(item) => setShareTarget(item)}
              onMove={() =>
                setPickerState({ mode: 'move', paths: selectedItems.map((i) => i.path) })
              }
              onDelete={() => setDeleteTargets(selectedItems)}
              onToggleStar={handleToggleStar}
              onNotify={notify}
            />
          )}
          </div>
        </div>
      </div>

      <ContextMenu
        menu={contextMenu}
        selectedCount={selectedItems.length}
        scope={scope}
        canWrite={canWrite}
        onClose={() => setContextMenu(null)}
        onOpen={handleOpenItem}
        onDownload={() => handleDownloadPaths(selectedItems)}
        onShare={(item) => setShareTarget(item)}
        onDetails={(item) => {
          setSelectedPaths(new Set([item.path]));
          setDetailsOpen(true);
          localStorage.setItem('ferrodrive_details_open', '1');
        }}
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
            setDetailsRefreshKey((k) => k + 1);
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
            setDetailsRefreshKey((k) => k + 1);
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

      {shareTarget && (
        <ShareModal
          targetItem={shareTarget}
          allowPublicShares={authMode.allowPublicShares !== false}
          onClose={() => setShareTarget(null)}
          onNotify={notify}
          onChanged={() => setDetailsRefreshKey((k) => k + 1)}
        />
      )}

      {showAppPasswords && (
        <AppPasswordsModal
          username={user.username}
          onClose={() => setShowAppPasswords(false)}
          onNotify={notify}
        />
      )}

      {showSessions && (
        <UserSessionsModal
          onClose={() => setShowSessions(false)}
          onNotify={notify}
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
        onDismiss={clearUploads}
      />

      <ToastStack toasts={toasts} />
    </div>
  );
}
