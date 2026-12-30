import { useEffect, useRef, useState } from 'react';
import {
  Activity,
  Cloud,
  FilePlus2,
  FolderPlus,
  FolderSearch,
  FolderUp,
  HardDrive,
  KeyRound,
  LayoutGrid,
  List,
  LogOut,
  Menu,
  Monitor,
  Moon,
  Search,
  Settings,
  Sun,
  Upload,
  X,
} from 'lucide-react';
import type { FileScope, ThemeMode, UserProfile, ViewMode } from '../types';

interface TopBarProps {
  appName: string;
  scope: FileScope;
  user: UserProfile;
  canWrite: boolean;
  search: string;
  onSearchChange: (val: string) => void;
  recursiveSearch: boolean;
  onToggleRecursiveSearch: () => void;
  contentSearch: boolean;
  onToggleContentSearch: () => void;
  searchInputRef: React.RefObject<HTMLInputElement | null>;
  viewMode: ViewMode;
  onViewModeChange: (mode: ViewMode) => void;
  theme: ThemeMode;
  onThemeChange: (mode: ThemeMode) => void;
  onToggleMobileMenu: () => void;
  onGoHome: () => void;
  onUploadFiles: () => void;
  onUploadFolder: () => void;
  onNewFile: () => void;
  onNewFolder: () => void;
  onOpenAdmin: () => void;
  onOpenAppPasswords: () => void;
  onOpenSessions: () => void;
  onOpenChangePassword: () => void;
  onLogout: () => void;
}

export function TopBar({
  appName,
  scope,
  user,
  canWrite,
  search,
  onSearchChange,
  recursiveSearch,
  onToggleRecursiveSearch,
  contentSearch,
  onToggleContentSearch,
  searchInputRef,
  viewMode,
  onViewModeChange,
  theme,
  onThemeChange,
  onToggleMobileMenu,
  onGoHome,
  onUploadFiles,
  onUploadFolder,
  onNewFile,
  onNewFolder,
  onOpenAdmin,
  onOpenAppPasswords,
  onOpenSessions,
  onOpenChangePassword,
  onLogout,
}: TopBarProps) {
  const [uploadMenuOpen, setUploadMenuOpen] = useState(false);
  const [userMenuOpen, setUserMenuOpen] = useState(false);
  const uploadMenuRef = useRef<HTMLDivElement>(null);
  const userMenuRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    function handleOutside(e: MouseEvent) {
      if (uploadMenuRef.current && !uploadMenuRef.current.contains(e.target as Node)) {
        setUploadMenuOpen(false);
      }
      if (userMenuRef.current && !userMenuRef.current.contains(e.target as Node)) {
        setUserMenuOpen(false);
      }
    }
    document.addEventListener('mousedown', handleOutside);
    return () => document.removeEventListener('mousedown', handleOutside);
  }, []);

  const initials = (user.displayName || user.username || 'U')
    .split(/\s+/)
    .map((p) => p[0])
    .join('')
    .slice(0, 2)
    .toUpperCase();

  const providerBadge =
    user.authProvider === 'oidc'
      ? 'OIDC SSO'
      : user.authProvider === 'ldap'
      ? 'LDAP'
      : 'Local';

  const showSearch = scope !== 'storage' && scope !== 'admin' && scope !== 'shares';
  const showRecursiveToggle = scope === 'home' || scope === 'search';
  const showViewToggle =
    scope !== 'storage' && scope !== 'trash' && scope !== 'admin' && scope !== 'shares';

  return (
    <header className="shrink-0 sticky top-0 z-30 h-14 border-b border-zinc-200 dark:border-zinc-800 bg-white/90 dark:bg-zinc-900/90 backdrop-blur-md">
      <div className="h-full px-3 sm:px-5 flex items-center gap-2 sm:gap-4">
        {/* Mobile sidebar menu trigger */}
        <button
          onClick={onToggleMobileMenu}
          className="md:hidden p-2 -ml-1 rounded-lg text-zinc-600 dark:text-zinc-300 hover:bg-zinc-100 dark:hover:bg-zinc-800 shrink-0"
          aria-label="Open navigation menu"
        >
          <Menu className="w-5 h-5" />
        </button>

        {/* Brand */}
        <button
          onClick={onGoHome}
          className="flex items-center gap-2 shrink-0 rounded-lg px-1.5 py-1 hover:bg-zinc-100 dark:hover:bg-zinc-800 transition-colors"
          title="Go to My Home"
        >
          <span className="w-8 h-8 rounded-lg bg-blue-600 text-white flex items-center justify-center shadow-sm">
            <Cloud className="w-4 h-4" />
          </span>
          <span className="font-semibold text-[15px] tracking-tight hidden sm:inline">
            {appName}
          </span>
        </button>

        {/* Center Search */}
        <div className="flex-1 max-w-xl mx-auto min-w-0">
          {showSearch && (
            <div className="relative">
              <Search className="w-4 h-4 text-zinc-400 absolute left-3 top-1/2 -translate-y-1/2 pointer-events-none" />
              <input
                ref={searchInputRef}
                type="text"
                value={search}
                onChange={(e) => onSearchChange(e.target.value)}
                placeholder={
                  recursiveSearch && showRecursiveToggle
                    ? 'Search all subfolders (Ctrl+K)...'
                    : 'Filter current folder...'
                }
                className={`w-full h-9 pl-9 ${
                  showRecursiveToggle ? (recursiveSearch ? 'pr-32' : 'pr-20') : 'pr-9'
                } text-sm rounded-lg bg-zinc-100 dark:bg-zinc-800/80 border border-transparent focus:border-blue-500 focus:bg-white dark:focus:bg-zinc-900 focus:outline-none transition-colors placeholder:text-zinc-400 dark:placeholder:text-zinc-500`}
              />
              <div className="absolute right-1.5 top-1/2 -translate-y-1/2 flex items-center gap-1">
                {search && (
                  <button
                    onClick={() => onSearchChange('')}
                    className="p-0.5 rounded text-zinc-400 hover:text-zinc-600 dark:hover:text-zinc-200"
                    aria-label="Clear search"
                  >
                    <X className="w-3.5 h-3.5" />
                  </button>
                )}
                {showRecursiveToggle && (
                  <>
                    <button
                      type="button"
                      onClick={onToggleRecursiveSearch}
                      title="Search all subfolders (Ctrl+K)"
                      aria-label="Toggle recursive search"
                      aria-pressed={recursiveSearch}
                      className={`h-6 px-1.5 rounded text-[11px] font-medium flex items-center gap-1 transition-colors ${
                        recursiveSearch
                          ? 'bg-blue-100 dark:bg-blue-950 text-blue-700 dark:text-blue-300'
                          : 'text-zinc-500 hover:bg-zinc-200/80 dark:hover:bg-zinc-700/80'
                      }`}
                    >
                      <FolderSearch className="w-3 h-3" />
                      <span>All</span>
                    </button>
                    {recursiveSearch && (
                      <button
                        type="button"
                        onClick={onToggleContentSearch}
                        title="Also search inside text, markdown, and code files"
                        aria-label="Toggle content search"
                        aria-pressed={contentSearch}
                        className={`h-6 px-1.5 rounded text-[11px] font-medium flex items-center transition-colors ${
                          contentSearch
                            ? 'bg-emerald-100 dark:bg-emerald-950 text-emerald-700 dark:text-emerald-300'
                            : 'text-zinc-500 hover:bg-zinc-200/80 dark:hover:bg-zinc-700/80'
                        }`}
                      >
                        Text
                      </button>
                    )}
                  </>
                )}
              </div>
            </div>
          )}
        </div>

        {/* Right Actions */}
        <div className="flex items-center gap-1.5 sm:gap-2 shrink-0">
          {/* Upload Split Button */}
          {canWrite && (
            <div className="relative" ref={uploadMenuRef}>
              <div className="flex items-center rounded-lg bg-blue-600 hover:bg-blue-700 text-white shadow-sm overflow-hidden transition-colors">
                <button
                  onClick={onUploadFiles}
                  className="h-9 px-2.5 sm:px-3.5 flex items-center gap-1.5 text-sm font-medium"
                  title="Upload files"
                  aria-label="Upload"
                >
                  <Upload className="w-4 h-4" />
                  <span className="hidden sm:inline">Upload</span>
                </button>
                <button
                  onClick={() => setUploadMenuOpen((o) => !o)}
                  className="h-9 px-1.5 border-l border-blue-500/70 hover:bg-blue-700/80 flex items-center"
                  title="Upload options"
                  aria-label="Upload options"
                >
                  <svg className="w-3.5 h-3.5" viewBox="0 0 20 20" fill="currentColor">
                    <path
                      fillRule="evenodd"
                      d="M5.23 7.21a.75.75 0 011.06.02L10 11.168l3.71-3.938a.75.75 0 111.08 1.04l-4.25 4.5a.75.75 0 01-1.08 0l-4.25-4.5a.75.75 0 01.02-1.06z"
                      clipRule="evenodd"
                    />
                  </svg>
                </button>
              </div>
              {uploadMenuOpen && (
                <div className="absolute right-0 mt-1.5 w-44 rounded-xl border border-zinc-200 dark:border-zinc-700 bg-white dark:bg-zinc-900 shadow-lg py-1 z-40">
                  <button
                    onClick={() => {
                      setUploadMenuOpen(false);
                      onUploadFiles();
                    }}
                    className="w-full px-3 py-2 text-sm flex items-center gap-2.5 hover:bg-zinc-100 dark:hover:bg-zinc-800"
                  >
                    <Upload className="w-4 h-4 text-zinc-500" />
                    Upload files
                  </button>
                  <button
                    onClick={() => {
                      setUploadMenuOpen(false);
                      onUploadFolder();
                    }}
                    className="w-full px-3 py-2 text-sm flex items-center gap-2.5 hover:bg-zinc-100 dark:hover:bg-zinc-800"
                  >
                    <FolderUp className="w-4 h-4 text-zinc-500" />
                    Upload folder
                  </button>
                </div>
              )}
            </div>
          )}

          {/* New File */}
          {canWrite && (
            <button
              onClick={onNewFile}
              className="h-9 px-2.5 sm:px-3 rounded-lg border border-zinc-200 dark:border-zinc-700 bg-white dark:bg-zinc-900 hover:bg-zinc-100 dark:hover:bg-zinc-800 text-sm font-medium flex items-center gap-1.5 transition-colors"
              title="New file"
              aria-label="New File"
            >
              <FilePlus2 className="w-4 h-4 text-zinc-600 dark:text-zinc-300" />
              <span className="hidden lg:inline">New File</span>
            </button>
          )}

          {/* New Folder */}
          {canWrite && (
            <button
              onClick={onNewFolder}
              className="h-9 px-2.5 sm:px-3 rounded-lg border border-zinc-200 dark:border-zinc-700 bg-white dark:bg-zinc-900 hover:bg-zinc-100 dark:hover:bg-zinc-800 text-sm font-medium flex items-center gap-1.5 transition-colors"
              title="New folder"
              aria-label="New Folder"
            >
              <FolderPlus className="w-4 h-4 text-zinc-600 dark:text-zinc-300" />
              <span className="hidden md:inline">New Folder</span>
            </button>
          )}

          {/* View Toggle */}
          {showViewToggle && (
            <div className="hidden sm:flex items-center rounded-lg border border-zinc-200 dark:border-zinc-700 bg-zinc-100 dark:bg-zinc-800 p-0.5">
              <button
                onClick={() => onViewModeChange('list')}
                className={`p-1.5 rounded-md transition-colors ${
                  viewMode === 'list'
                    ? 'bg-white dark:bg-zinc-900 text-zinc-900 dark:text-zinc-100 shadow-xs'
                    : 'text-zinc-500 hover:text-zinc-800 dark:hover:text-zinc-200'
                }`}
                title="List view"
                aria-label="List view"
              >
                <List className="w-4 h-4" />
              </button>
              <button
                onClick={() => onViewModeChange('grid')}
                className={`p-1.5 rounded-md transition-colors ${
                  viewMode === 'grid'
                    ? 'bg-white dark:bg-zinc-900 text-zinc-900 dark:text-zinc-100 shadow-xs'
                    : 'text-zinc-500 hover:text-zinc-800 dark:hover:text-zinc-200'
                }`}
                title="Grid view"
                aria-label="Grid view"
              >
                <LayoutGrid className="w-4 h-4" />
              </button>
            </div>
          )}

          {/* User Avatar Menu */}
          <div className="relative" ref={userMenuRef}>
            <button
              onClick={() => setUserMenuOpen((o) => !o)}
              className="w-9 h-9 rounded-full bg-zinc-200 dark:bg-zinc-700 hover:ring-2 hover:ring-blue-500/40 text-zinc-800 dark:text-zinc-100 text-xs font-semibold flex items-center justify-center transition-all"
              title={user.displayName}
              aria-label="User menu"
            >
              {initials}
            </button>
            {userMenuOpen && (
              <div className="absolute right-0 mt-2 w-64 rounded-xl border border-zinc-200 dark:border-zinc-700 bg-white dark:bg-zinc-900 shadow-xl py-1.5 z-40">
                <div className="px-3.5 py-2.5 border-b border-zinc-100 dark:border-zinc-800">
                  <div className="text-sm font-semibold truncate">{user.displayName}</div>
                  <div className="text-xs text-zinc-500 dark:text-zinc-400 truncate">
                    {user.email || user.username}
                  </div>
                  <div className="mt-1.5 flex items-center gap-1.5 flex-wrap">
                    <span className="inline-flex items-center px-1.5 py-0.5 rounded text-[10px] font-medium uppercase tracking-wide bg-zinc-100 dark:bg-zinc-800 text-zinc-600 dark:text-zinc-300">
                      {providerBadge}
                    </span>
                    {user.role === 'admin' && (
                      <span className="inline-flex items-center px-1.5 py-0.5 rounded text-[10px] font-medium uppercase tracking-wide bg-blue-100 dark:bg-blue-950 text-blue-700 dark:text-blue-300">
                        Admin
                      </span>
                    )}
                  </div>
                </div>

                {/* Mobile View Toggle */}
                {showViewToggle && (
                  <div className="sm:hidden px-3.5 py-2 border-b border-zinc-100 dark:border-zinc-800 flex items-center justify-between">
                    <span className="text-xs text-zinc-500 dark:text-zinc-400">Layout</span>
                    <div className="flex items-center gap-1">
                      <button
                        onClick={() => onViewModeChange('list')}
                        className={`p-1.5 rounded ${
                          viewMode === 'list'
                            ? 'bg-zinc-200 dark:bg-zinc-700 text-zinc-900 dark:text-white'
                            : 'text-zinc-500'
                        }`}
                      >
                        <List className="w-3.5 h-3.5" />
                      </button>
                      <button
                        onClick={() => onViewModeChange('grid')}
                        className={`p-1.5 rounded ${
                          viewMode === 'grid'
                            ? 'bg-zinc-200 dark:bg-zinc-700 text-zinc-900 dark:text-white'
                            : 'text-zinc-500'
                        }`}
                      >
                        <LayoutGrid className="w-3.5 h-3.5" />
                      </button>
                    </div>
                  </div>
                )}

                {user.role === 'admin' && (
                  <button
                    onClick={() => {
                      setUserMenuOpen(false);
                      onOpenAdmin();
                    }}
                    className="w-full px-3.5 py-2 text-sm flex items-center gap-2.5 hover:bg-zinc-100 dark:hover:bg-zinc-800"
                  >
                    <Settings className="w-4 h-4 text-blue-500" />
                    Admin Settings
                  </button>
                )}

                <button
                  onClick={() => {
                    setUserMenuOpen(false);
                    onOpenAppPasswords();
                  }}
                  className="w-full px-3.5 py-2 text-sm flex items-center gap-2.5 hover:bg-zinc-100 dark:hover:bg-zinc-800"
                >
                  <HardDrive className="w-4 h-4 text-zinc-500" />
                  App Passwords (WebDAV)
                </button>

                <button
                  onClick={() => {
                    setUserMenuOpen(false);
                    onOpenSessions();
                  }}
                  className="w-full px-3.5 py-2 text-sm flex items-center gap-2.5 hover:bg-zinc-100 dark:hover:bg-zinc-800"
                >
                  <Activity className="w-4 h-4 text-zinc-500" />
                  Active Sessions
                </button>

                {user.authProvider === 'local' && (
                  <button
                    onClick={() => {
                      setUserMenuOpen(false);
                      onOpenChangePassword();
                    }}
                    className="w-full px-3.5 py-2 text-sm flex items-center gap-2.5 hover:bg-zinc-100 dark:hover:bg-zinc-800"
                  >
                    <KeyRound className="w-4 h-4 text-zinc-500" />
                    Change Password
                  </button>
                )}

                <div className="px-3.5 py-2 border-y border-zinc-100 dark:border-zinc-800 my-1">
                  <div className="text-[11px] font-medium text-zinc-500 dark:text-zinc-400 mb-1.5">
                    Theme
                  </div>
                  <div className="grid grid-cols-3 gap-1 bg-zinc-100 dark:bg-zinc-800 p-0.5 rounded-lg">
                    {(
                      [
                        { id: 'light', label: 'Light', icon: Sun },
                        { id: 'dark', label: 'Dark', icon: Moon },
                        { id: 'system', label: 'Auto', icon: Monitor },
                      ] as const
                    ).map(({ id, label, icon: Icon }) => (
                      <button
                        key={id}
                        onClick={() => onThemeChange(id)}
                        className={`flex items-center justify-center gap-1 py-1 px-1.5 rounded-md text-xs font-medium transition-colors ${
                          theme === id
                            ? 'bg-white dark:bg-zinc-900 text-zinc-900 dark:text-zinc-100 shadow-xs'
                            : 'text-zinc-500 hover:text-zinc-800 dark:hover:text-zinc-200'
                        }`}
                      >
                        <Icon className="w-3.5 h-3.5" />
                        {label}
                      </button>
                    ))}
                  </div>
                </div>

                <button
                  onClick={() => {
                    setUserMenuOpen(false);
                    onLogout();
                  }}
                  className="w-full px-3.5 py-2 text-sm flex items-center gap-2.5 text-red-600 dark:text-red-400 hover:bg-red-50 dark:hover:bg-red-950/30"
                >
                  <LogOut className="w-4 h-4" />
                  Logout
                </button>
              </div>
            )}
          </div>
        </div>
      </div>
    </header>
  );
}
