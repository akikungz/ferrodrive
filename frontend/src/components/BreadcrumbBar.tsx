import { useState } from 'react';
import {
  ChevronRight,
  Copy,
  Download,
  Eye,
  FolderInput,
  Link2,
  PanelRight,
  Pencil,
  RefreshCw,
  Trash2,
  X,
} from 'lucide-react';
import type { AccessPermission, BreadcrumbItem, FileScope } from '../types';
import {
  isInternalDrag,
  isInvalidDropTarget,
  readDraggedPaths,
} from '../utils/dragMove';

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
  onDropMove?: (sources: string[], targetDir: string) => void;
  showDetailsToggle?: boolean;
  detailsOpen?: boolean;
  onToggleDetails?: () => void;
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
  onDropMove,
  showDetailsToggle = false,
  detailsOpen = false,
  onToggleDetails,
}: BreadcrumbBarProps) {
  const [dropCrumbPath, setDropCrumbPath] = useState<string | null>(null);
  const isOwner = scope === 'home';
  const canWrite = permission === 'owner' || permission === 'editor';
  const inSharedRoot = scope === 'shared_root';

  return (
    <div className="shrink-0 min-h-12 px-3 sm:px-5 py-2 border-b border-zinc-200 dark:border-zinc-800 bg-zinc-50/80 dark:bg-zinc-950/80 flex items-center justify-between gap-3 flex-wrap">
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
          {showDetailsToggle && onToggleDetails && (
            <button
              onClick={onToggleDetails}
              className={`ml-auto h-8 px-2.5 rounded-lg text-xs font-medium flex items-center gap-1.5 transition-colors shrink-0 ${
                detailsOpen
                  ? 'bg-blue-100 dark:bg-blue-950 text-blue-700 dark:text-blue-300'
                  : 'text-zinc-600 dark:text-zinc-300 hover:bg-zinc-200/80 dark:hover:bg-zinc-800'
              }`}
              title="Toggle details panel (Alt+I)"
              aria-label="Toggle details panel"
              aria-pressed={detailsOpen}
            >
              <PanelRight className="w-3.5 h-3.5" />
              <span className="hidden sm:inline">Details</span>
            </button>
          )}
        </div>
      ) : (
        <>
          <div className="flex items-center gap-2 min-w-0 flex-1 overflow-x-auto no-scrollbar">
            <nav aria-label="Breadcrumb" className="flex items-center gap-0.5 min-w-0">
              {breadcrumbs.map((crumb, idx) => {
                const isLast = idx === breadcrumbs.length - 1;
                const acceptsDrop = isOwner && !isLast && Boolean(onDropMove);
                const isCrumbDropTarget = dropCrumbPath === crumb.path;
                return (
                  <div key={crumb.path} className="flex items-center shrink-0">
                    {idx > 0 && (
                      <ChevronRight className="w-4 h-4 text-zinc-400 dark:text-zinc-600 mx-0.5" />
                    )}
                    <button
                      onClick={() => onNavigate(crumb.path)}
                      onDragOver={(e) => {
                        if (!acceptsDrop || !isInternalDrag(e.dataTransfer)) return;
                        e.preventDefault();
                        e.stopPropagation();
                        e.dataTransfer.dropEffect = 'move';
                        if (dropCrumbPath !== crumb.path) setDropCrumbPath(crumb.path);
                      }}
                      onDragLeave={() => {
                        if (dropCrumbPath === crumb.path) setDropCrumbPath(null);
                      }}
                      onDrop={(e) => {
                        if (!acceptsDrop || !isInternalDrag(e.dataTransfer)) return;
                        e.preventDefault();
                        e.stopPropagation();
                        setDropCrumbPath(null);
                        const sources = readDraggedPaths(e.dataTransfer).filter(
                          (s) => !isInvalidDropTarget(s, crumb.path)
                        );
                        if (sources.length > 0 && onDropMove) {
                          onDropMove(sources, crumb.path);
                        }
                      }}
                      className={`px-2 py-1 rounded-md text-sm transition-colors max-w-[180px] truncate ${
                        isCrumbDropTarget
                          ? 'ring-2 ring-blue-500 bg-blue-500/10 text-blue-700 dark:text-blue-300 font-medium'
                          : isLast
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
            {showDetailsToggle && onToggleDetails && (
              <button
                onClick={onToggleDetails}
                className={`h-8 px-2.5 rounded-lg text-xs font-medium flex items-center gap-1.5 transition-colors shrink-0 ${
                  detailsOpen
                    ? 'bg-blue-100 dark:bg-blue-950 text-blue-700 dark:text-blue-300'
                    : 'text-zinc-600 dark:text-zinc-300 hover:bg-zinc-200/80 dark:hover:bg-zinc-800'
                }`}
                title="Toggle details panel (Alt+I)"
                aria-label="Toggle details panel"
                aria-pressed={detailsOpen}
              >
                <PanelRight className="w-3.5 h-3.5" />
                <span className="hidden sm:inline">Details</span>
              </button>
            )}
          </div>
        </>
      )}
    </div>
  );
}
