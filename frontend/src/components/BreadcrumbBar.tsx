import {
  ChevronRight,
  Copy,
  Download,
  FolderInput,
  Home,
  Link2,
  Pencil,
  RefreshCw,
  Trash2,
  X,
} from 'lucide-react';
import type { BreadcrumbItem } from '../types';

interface BreadcrumbBarProps {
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
            {selectedCount === 1 && (
              <button
                onClick={onShareSelected}
                className="h-8 px-2.5 rounded-lg text-xs font-medium flex items-center gap-1.5 hover:bg-zinc-200/80 dark:hover:bg-zinc-800 transition-colors"
              >
                <Link2 className="w-3.5 h-3.5" />
                <span>Share</span>
              </button>
            )}
            <button
              onClick={onMoveSelected}
              className="h-8 px-2.5 rounded-lg text-xs font-medium flex items-center gap-1.5 hover:bg-zinc-200/80 dark:hover:bg-zinc-800 transition-colors"
            >
              <FolderInput className="w-3.5 h-3.5" />
              <span>Move</span>
            </button>
            <button
              onClick={onCopySelected}
              className="h-8 px-2.5 rounded-lg text-xs font-medium flex items-center gap-1.5 hover:bg-zinc-200/80 dark:hover:bg-zinc-800 transition-colors"
            >
              <Copy className="w-3.5 h-3.5" />
              <span>Copy</span>
            </button>
            {selectedCount === 1 && (
              <button
                onClick={onRenameSelected}
                className="h-8 px-2.5 rounded-lg text-xs font-medium flex items-center gap-1.5 hover:bg-zinc-200/80 dark:hover:bg-zinc-800 transition-colors"
              >
                <Pencil className="w-3.5 h-3.5" />
                <span>Rename</span>
              </button>
            )}
            <button
              onClick={onDeleteSelected}
              className="h-8 px-2.5 rounded-lg text-xs font-medium flex items-center gap-1.5 text-red-600 dark:text-red-400 hover:bg-red-50 dark:hover:bg-red-950/40 transition-colors"
            >
              <Trash2 className="w-3.5 h-3.5" />
              <span>Delete</span>
            </button>
          </div>
        </div>
      ) : (
        <>
          <nav
            aria-label="Breadcrumb"
            className="flex items-center gap-0.5 overflow-x-auto no-scrollbar min-w-0 flex-1"
          >
            {breadcrumbs.map((crumb, idx) => {
              const isLast = idx === breadcrumbs.length - 1;
              return (
                <div key={crumb.path} className="flex items-center shrink-0">
                  {idx > 0 && (
                    <ChevronRight className="w-4 h-4 text-zinc-400 dark:text-zinc-600 mx-0.5" />
                  )}
                  <button
                    onClick={() => onNavigate(crumb.path)}
                    className={`flex items-center gap-1.5 px-2 py-1 rounded-md text-sm transition-colors max-w-[200px] truncate ${
                      isLast
                        ? 'font-semibold text-zinc-900 dark:text-zinc-100 bg-zinc-200/60 dark:bg-zinc-800/80'
                        : 'text-zinc-600 dark:text-zinc-400 hover:bg-zinc-200/60 dark:hover:bg-zinc-800 hover:text-zinc-900 dark:hover:text-zinc-100'
                    }`}
                  >
                    {idx === 0 && <Home className="w-3.5 h-3.5 shrink-0" />}
                    <span className="truncate">{crumb.name}</span>
                  </button>
                </div>
              );
            })}
          </nav>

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
