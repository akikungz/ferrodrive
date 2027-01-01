import {
  ArrowDown,
  ArrowUp,
  Download,
  Eye,
  Link2,
  MoreHorizontal,
  Star,
} from 'lucide-react';
import { useState } from 'react';
import { formatBytes, formatDate } from '../api';
import type { FileItem, SortField, SortOrder } from '../types';
import {
  DRAG_MOVE_MIME,
  isInternalDrag,
  isInvalidDropTarget,
  readDraggedPaths,
} from '../utils/dragMove';
import { FileIcon } from './FileIcon';

interface FileListViewProps {
  items: FileItem[];
  selectedPaths: Set<string>;
  sort: SortField;
  order: SortOrder;
  onSortChange: (field: SortField) => void;
  onToggleSelect: (path: string, event: React.MouseEvent) => void;
  onToggleSelectAll: () => void;
  onOpenItem: (item: FileItem) => void;
  onDownloadItem: (item: FileItem) => void;
  onShareItem: (item: FileItem) => void;
  onToggleStar?: (item: FileItem) => void;
  onContextMenu: (e: React.MouseEvent, item: FileItem) => void;
  showParentPath?: boolean;
  readOnly?: boolean;
  canShare?: boolean;
  canMove?: boolean;
  onDropMove?: (sources: string[], targetDir: string) => void;
}

export function FileListView({
  items,
  selectedPaths,
  sort,
  order,
  onSortChange,
  onToggleSelect,
  onToggleSelectAll,
  onOpenItem,
  onDownloadItem,
  onShareItem,
  onToggleStar,
  onContextMenu,
  showParentPath = false,
  readOnly = false,
  canShare = true,
  canMove = false,
  onDropMove,
}: FileListViewProps) {
  const [draggingPath, setDraggingPath] = useState<string | null>(null);
  const [dropTargetPath, setDropTargetPath] = useState<string | null>(null);
  const allSelected = items.length > 0 && items.every((i) => selectedPaths.has(i.path));

  const renderSortIcon = (field: SortField) => {
    if (sort !== field) return null;
    return order === 'asc' ? (
      <ArrowUp className="w-3.5 h-3.5 inline ml-1" />
    ) : (
      <ArrowDown className="w-3.5 h-3.5 inline ml-1" />
    );
  };

  return (
    <div className="w-full shrink-0 overflow-x-auto pb-20">
      <table className="w-full border-collapse text-sm">
        <thead>
          <tr className="border-b border-zinc-200 dark:border-zinc-800 text-left text-xs font-medium text-zinc-500 dark:text-zinc-400 select-none">
            {!readOnly && (
              <th className="w-10 pl-4 pr-2 py-2.5">
                <input
                  type="checkbox"
                  checked={allSelected}
                  onChange={onToggleSelectAll}
                  className="w-4 h-4 rounded border-zinc-300 dark:border-zinc-600 accent-blue-600 cursor-pointer"
                  aria-label="Select all"
                />
              </th>
            )}
            <th className={`py-2.5 pr-3 ${readOnly ? 'pl-4' : ''}`}>
              <button
                onClick={() => onSortChange('name')}
                className="hover:text-zinc-900 dark:hover:text-zinc-100 transition-colors"
              >
                Name{renderSortIcon('name')}
              </button>
            </th>
            <th className="w-28 py-2.5 px-3 hidden sm:table-cell">
              <button
                onClick={() => onSortChange('size')}
                className="hover:text-zinc-900 dark:hover:text-zinc-100 transition-colors"
              >
                Size{renderSortIcon('size')}
              </button>
            </th>
            <th className="w-44 py-2.5 px-3 hidden md:table-cell">
              <button
                onClick={() => onSortChange('modified')}
                className="hover:text-zinc-900 dark:hover:text-zinc-100 transition-colors"
              >
                Modified{renderSortIcon('modified')}
              </button>
            </th>
            <th className="w-28 py-2.5 pr-4 text-right">Actions</th>
          </tr>
        </thead>
        <tbody className="divide-y divide-zinc-100 dark:divide-zinc-800/70">
          {items.map((item) => {
            const isSelected = selectedPaths.has(item.path);
            const isDropTarget = dropTargetPath === item.path;
            const isDragged = draggingPath === item.path;
            const rowDraggable = canMove && !readOnly;
            return (
              <tr
                key={item.path}
                draggable={rowDraggable}
                onDragStart={(e) => {
                  if (!rowDraggable) return;
                  const dragPaths = selectedPaths.has(item.path)
                    ? Array.from(selectedPaths)
                    : [item.path];
                  e.dataTransfer.setData(DRAG_MOVE_MIME, JSON.stringify(dragPaths));
                  e.dataTransfer.effectAllowed = 'move';
                  setDraggingPath(item.path);
                }}
                onDragEnd={() => {
                  setDraggingPath(null);
                  setDropTargetPath(null);
                }}
                onDragOver={(e) => {
                  if (!rowDraggable || !item.isDir || !isInternalDrag(e.dataTransfer)) return;
                  if (draggingPath && isInvalidDropTarget(draggingPath, item.path)) return;
                  e.preventDefault();
                  e.stopPropagation();
                  e.dataTransfer.dropEffect = 'move';
                  if (dropTargetPath !== item.path) setDropTargetPath(item.path);
                }}
                onDragLeave={() => {
                  if (dropTargetPath === item.path) setDropTargetPath(null);
                }}
                onDrop={(e) => {
                  if (!rowDraggable || !item.isDir || !isInternalDrag(e.dataTransfer)) return;
                  e.preventDefault();
                  e.stopPropagation();
                  setDropTargetPath(null);
                  setDraggingPath(null);
                  const sources = readDraggedPaths(e.dataTransfer).filter(
                    (s) => !isInvalidDropTarget(s, item.path)
                  );
                  if (sources.length > 0 && onDropMove) {
                    onDropMove(sources, item.path);
                  }
                }}
                onClick={(e) => {
                  if (readOnly) {
                    onOpenItem(item);
                  } else {
                    onToggleSelect(item.path, e);
                  }
                }}
                onDoubleClick={() => {
                  if (!readOnly) onOpenItem(item);
                }}
                onContextMenu={(e) => {
                  if (!readOnly) onContextMenu(e, item);
                }}
                className={`group select-none transition-colors cursor-pointer ${
                  isDragged ? 'opacity-50' : ''
                } ${
                  isDropTarget
                    ? 'ring-2 ring-inset ring-blue-500 bg-blue-500/10'
                    : isSelected
                    ? 'bg-blue-50/80 dark:bg-blue-950/35'
                    : 'hover:bg-zinc-100/80 dark:hover:bg-zinc-900/80'
                }`}
              >
                {!readOnly && (
                  <td
                    className="pl-4 pr-2 py-2.5"
                    onClick={(e) => {
                      e.stopPropagation();
                      onToggleSelect(item.path, e);
                    }}
                  >
                    <input
                      type="checkbox"
                      checked={isSelected}
                      onChange={() => {}}
                      className="w-4 h-4 rounded border-zinc-300 dark:border-zinc-600 accent-blue-600 cursor-pointer"
                      aria-label={`Select ${item.name}`}
                    />
                  </td>
                )}
                <td className={`py-2.5 pr-3 max-w-0 ${readOnly ? 'pl-4' : ''}`}>
                  <div className="flex items-center gap-3 min-w-0">
                    <FileIcon
                      category={item.category}
                      extension={item.extension}
                      className="w-5 h-5 shrink-0"
                    />
                    <div className="min-w-0">
                      <span
                        className="block truncate font-medium text-zinc-900 dark:text-zinc-100"
                        onClick={(e) => {
                          if (!readOnly && window.innerWidth < 768 && !e.metaKey && !e.ctrlKey && !e.shiftKey) {
                            e.stopPropagation();
                            onOpenItem(item);
                          }
                        }}
                        title={item.name}
                      >
                        {item.name}
                      </span>
                      {showParentPath && (
                        <span className="block truncate text-[11px] text-zinc-400 dark:text-zinc-500">
                          {item.path.slice(0, item.path.lastIndexOf('/')) || '/'}
                        </span>
                      )}
                      {item.snippet && (
                        <span className="block truncate text-[11px] font-mono text-emerald-700 dark:text-emerald-400 mt-0.5">
                          {item.matchLine ? `L${item.matchLine}: ` : ''}
                          {item.snippet}
                        </span>
                      )}
                    </div>
                  </div>
                </td>
                <td className="py-2.5 px-3 text-zinc-500 dark:text-zinc-400 tabular-nums hidden sm:table-cell">
                  {item.isDir ? '—' : formatBytes(item.size)}
                </td>
                <td className="py-2.5 px-3 text-zinc-500 dark:text-zinc-400 hidden md:table-cell whitespace-nowrap">
                  {formatDate(item.modifiedAt)}
                </td>
                <td
                  className="py-2.5 pr-4 text-right whitespace-nowrap"
                  onClick={(e) => e.stopPropagation()}
                >
                  <div className="inline-flex items-center gap-0.5 sm:opacity-0 sm:group-hover:opacity-100 focus-within:opacity-100 transition-opacity">
                    {!item.isDir && (
                      <button
                        onClick={() => onOpenItem(item)}
                        className="p-1.5 rounded-md text-zinc-500 hover:text-zinc-900 dark:hover:text-zinc-100 hover:bg-zinc-200/70 dark:hover:bg-zinc-800"
                        title="Preview"
                      >
                        <Eye className="w-4 h-4" />
                      </button>
                    )}
                    <button
                      onClick={() => onDownloadItem(item)}
                      className="p-1.5 rounded-md text-zinc-500 hover:text-zinc-900 dark:hover:text-zinc-100 hover:bg-zinc-200/70 dark:hover:bg-zinc-800"
                      title={item.isDir ? 'Download ZIP' : 'Download'}
                    >
                      <Download className="w-4 h-4" />
                    </button>
                    {!readOnly && (
                      <>
                        {onToggleStar && item.starred !== undefined && (
                          <button
                            onClick={() => onToggleStar(item)}
                            className={`p-1.5 rounded-md transition-colors ${
                              item.starred
                                ? 'text-amber-500 hover:text-amber-600'
                                : 'text-zinc-500 hover:text-amber-500'
                            } hover:bg-zinc-200/70 dark:hover:bg-zinc-800`}
                            title={item.starred ? 'Remove from Starred' : 'Add to Starred'}
                            aria-label={item.starred ? `Unstar ${item.name}` : `Star ${item.name}`}
                          >
                            <Star
                              className="w-4 h-4"
                              fill={item.starred ? 'currentColor' : 'none'}
                            />
                          </button>
                        )}
                        {canShare && (
                          <button
                            onClick={() => onShareItem(item)}
                            className="p-1.5 rounded-md text-zinc-500 hover:text-zinc-900 dark:hover:text-zinc-100 hover:bg-zinc-200/70 dark:hover:bg-zinc-800"
                            title="Share"
                          >
                            <Link2 className="w-4 h-4" />
                          </button>
                        )}
                        <button
                          onClick={(e) => onContextMenu(e, item)}
                          className="p-1.5 rounded-md text-zinc-500 hover:text-zinc-900 dark:hover:text-zinc-100 hover:bg-zinc-200/70 dark:hover:bg-zinc-800"
                          title="More actions"
                        >
                          <MoreHorizontal className="w-4 h-4" />
                        </button>
                      </>
                    )}
                  </div>
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}
