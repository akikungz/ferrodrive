import {
  ChevronRight,
  Copy,
  Download,
  Eye,
  FolderInput,
  Home,
  Link2,
  Pencil,
  RefreshCw,
  Trash2,
  Users,
  X,
} from 'lucide-react';
import type { AccessPermission, BreadcrumbItem, FileScope } from '../types';

interface BreadcrumbBarProps {
  scope: FileScope;
  permission: AccessPermission;
  breadcrumbs: BreadcrumbItem[];
  onNavigate: (path: string) => void;
  onRefresh: () => void;
  loading: boolean;
  itemCount: number;
  selectedCount: number;
  onClearSelection: () => void;
  onDownloadSelected: () => void;
  onShareSelected: () => void;
  onMoveSelected: () => void;
  onCopySelected: () => void;
  onRenameSelected: () => void;
  onDeleteSelected: () => void;
}

export function BreadcrumbBar({
  scope,
  permission,
  breadcrumbs,
  onNavigate,
  onRefresh,
  loading,
  itemCount,
  selectedCount,
  onClearSelection,
  onDownloadSelected,
  onShareSelected,
  onMoveSelected,
  onCopySelected,
  onRenameSelected,
  onDeleteSelected,
}: BreadcrumbBarProps) {
  const isOwner = scope === 'home';
  const canWrite = permission === 'owner' || permission === 'editor';
  const inSharedRoot = scope === 'shared_root';

  return (
    <div className="min-h-12 px-3 sm:px-5 py-2 border-b border-zinc-200 dark:border-zinc-800 bg-zinc-50/80 dark:bg-zinc-950/80 flex items-center justify-between gap-3 flex-wrap">
      {selectedCount > 0 ? (
        <div className="flex items-center gap-1.5 sm:gap-2 flex-wrap w-full">
          <div className="flex items-center gap-1.5 bg-blue-50 dark:bg-blue-950/50 text-blue-700 dark:text-blue-300 border border-blue-200 dark:border-blue-800/70 rounded-full px-3 py-1 text-xs font-medium">
            <span>{selectedCount} selected</span>
            <button
              onClick={onClearSelection}
              className="hover:bg-blue-200/60 dark:hover:bg-blue-900 rounded-full p-0.5"
              title="Clear selection"
            >
              <X className="w-3.5 h-3.5" />
            </button>
          </div>

          <div className="flex items-center gap-1 flex-wrap">
            <button
              onClick={onDownloadSelected}
              className="h-8 px-2.5 rounded-lg text-xs font-medium flex items-center gap-1.5 hover:bg-zinc-200/80 dark:hover:bg-zinc-800 transition-colors"
            >
              <Download className="w-3.5 h-3.5" />
              <span>{selectedCount > 1 ? 'Download ZIP' : 'Download'}</span>
            </button>
            {selectedCount === 1 && isOwner && (
              <button
                onClick={onShareSelected}
                className="h-8 px-2.5 rounded-lg text-xs font-medium flex items-center gap-1.5 hover:bg-zinc-200/80 dark:hover:bg-zinc-800 transition-colors"
              >
                <Link2 className="w-3.5 h-3.5" />
                <span>Share</span>
              </button>
            )}
            {isOwner && (
              <button
                onClick={onMoveSelected}
                className="h-8 px-2.5 rounded-lg text-xs font-medium flex items-center gap-1.5 hover:bg-zinc-200/80 dark:hover:bg-zinc-800 transition-colors"
              >
                <FolderInput className="w-3.5 h-3.5" />
                <span>Move</span>
              </button>
            )}
            {!inSharedRoot && (
              <button
                onClick={onCopySelected}
                className="h-8 px-2.5 rounded-lg text-xs font-medium flex items-center gap-1.5 hover:bg-zinc-200/80 dark:hover:bg-zinc-800 transition-colors"
              >
                <Copy className="w-3.5 h-3.5" />
                <span>Copy to Home</span>
              </button>
            )}
            {selectedCount === 1 && canWrite && !inSharedRoot && (
              <button
                onClick={onRenameSelected}
                className="h-8 px-2.5 rounded-lg text-xs font-medium flex items-center gap-1.5 hover:bg-zinc-200/80 dark:hover:bg-zinc-800 transition-colors"
              >
                <Pencil className="w-3.5 h-3.5" />
                <span>Rename</span>
              </button>
            )}
            {(canWrite || inSharedRoot) && (
              <button
                onClick={onDeleteSelected}
                className="h-8 px-2.5 rounded-lg text-xs font-medium flex items-center gap-1.5 text-red-600 dark:text-red-400 hover:bg-red-50 dark:hover:bg-red-950/40 transition-colors"
              >
                <Trash2 className="w-3.5 h-3.5" />
                <span>{inSharedRoot ? 'Remove' : 'Delete'}</span>
              </button>
            )}
          </div>
        </div>
      ) : (
        <>
          <div className="flex items-center gap-2 min-w-0 flex-1 overflow-x-auto no-scrollbar">
            {/* Scope Switcher: Linux-style Home vs Shared with me */}
            <div className="inline-flex items-center rounded-lg border border-zinc-200 dark:border-zinc-700 bg-zinc-100 dark:bg-zinc-800/80 p-0.5 shrink-0">
              <button
                onClick={() => onNavigate('/')}
                className={`px-2 py-1 rounded-md text-xs font-medium flex items-center gap-1 transition-colors ${
                  isOwner
                    ? 'bg-white dark:bg-zinc-900 text-zinc-900 dark:text-zinc-100 shadow-xs'
                    : 'text-zinc-500 hover:text-zinc-800 dark:hover:text-zinc-200'
                }`}
                title="My Home (~)"
              >
                <Home className="w-3.5 h-3.5" />
                <span className="hidden sm:inline">My Home</span>
              </button>
              <button
                onClick={() => onNavigate('/@shared')}
                className={`px-2 py-1 rounded-md text-xs font-medium flex items-center gap-1 transition-colors ${
                  !isOwner
                    ? 'bg-white dark:bg-zinc-900 text-zinc-900 dark:text-zinc-100 shadow-xs'
                    : 'text-zinc-500 hover:text-zinc-800 dark:hover:text-zinc-200'
                }`}
                title="Shared with me"
              >
                <Users className="w-3.5 h-3.5" />
                <span className="hidden sm:inline">Shared</span>
              </button>
            </div>

            <nav aria-label="Breadcrumb" className="flex items-center gap-0.5 min-w-0">
              {breadcrumbs.slice(isOwner ? 1 : 0).map((crumb, idx) => {
                const list = breadcrumbs.slice(isOwner ? 1 : 0);
                const isLast = idx === list.length - 1;
                return (
                  <div key={crumb.path} className="flex items-center shrink-0">
                    {(isOwner || idx > 0) && (
                      <ChevronRight className="w-4 h-4 text-zinc-400 dark:text-zinc-600 mx-0.5" />
                    )}
                    <button
                      onClick={() => onNavigate(crumb.path)}
                      className={`px-2 py-1 rounded-md text-sm transition-colors max-w-[180px] truncate ${
                        isLast
                          ? 'font-semibold text-zinc-900 dark:text-zinc-100 bg-zinc-200/60 dark:bg-zinc-800/80'
                          : 'text-zinc-600 dark:text-zinc-400 hover:bg-zinc-200/60 dark:hover:bg-zinc-800 hover:text-zinc-900 dark:hover:text-zinc-100'
                      }`}
                    >
                      {crumb.name}
                    </button>
                  </div>
                );
              })}
            </nav>

            {scope === 'shared_item' && permission === 'viewer' && (
              <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-[11px] font-medium bg-amber-100 text-amber-800 dark:bg-amber-950/60 dark:text-amber-300 shrink-0">
                <Eye className="w-3 h-3" />
                Read-only
              </span>
            )}
          </div>

          <div className="flex items-center gap-2 shrink-0">
            <span className="text-xs text-zinc-500 dark:text-zinc-400 hidden sm:inline">
              {itemCount} {itemCount === 1 ? 'item' : 'items'}
            </span>
            <button
              onClick={onRefresh}
              className="p-1.5 rounded-lg text-zinc-500 hover:text-zinc-800 dark:hover:text-zinc-200 hover:bg-zinc-200/60 dark:hover:bg-zinc-800 transition-colors"
              title="Refresh"
              aria-label="Refresh"
            >
              <RefreshCw className={`w-4 h-4 ${loading ? 'animate-spin' : ''}`} />
            </button>
          </div>
        </>
      )}
    </div>
  );
}
