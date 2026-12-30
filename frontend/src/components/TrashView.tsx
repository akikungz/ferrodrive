import { RotateCcw, Trash2 } from 'lucide-react';
import { formatBytes, formatDate } from '../api';
import type { TrashItemDto } from '../types';
import { FileIcon } from './FileIcon';

interface TrashViewProps {
  items: TrashItemDto[];
  retentionDays: number;
  selectedIds: Set<string>;
  onToggleSelect: (id: string) => void;
  onToggleSelectAll: () => void;
  onRestore: (ids: string[]) => void;
  onDeleteForever: (items: TrashItemDto[]) => void;
  onEmptyTrash: () => void;
}

export function TrashView({
  items,
  retentionDays,
  selectedIds,
  onToggleSelect,
  onToggleSelectAll,
  onRestore,
  onDeleteForever,
  onEmptyTrash,
}: TrashViewProps) {
  const allSelected = items.length > 0 && items.every((i) => selectedIds.has(i.id));
  const selectedItems = items.filter((i) => selectedIds.has(i.id));

  return (
    <div className="flex-1 flex flex-col min-h-0">
      {/* Retention banner & bulk actions */}
      <div className="shrink-0 px-3 sm:px-5 py-2.5 border-b border-zinc-200 dark:border-zinc-800 bg-amber-50/70 dark:bg-amber-950/20 flex items-center justify-between gap-3 flex-wrap">
        <p className="text-xs text-amber-800 dark:text-amber-300">
          {selectedItems.length > 0
            ? `${selectedItems.length} item(s) selected in Trash.`
            : `Items in Trash are automatically deleted after ${retentionDays} days.`}
        </p>

        <div className="flex items-center gap-2 shrink-0">
          {selectedItems.length > 0 ? (
            <>
              <button
                onClick={() => onRestore(selectedItems.map((i) => i.id))}
                className="h-8 px-3 rounded-lg bg-blue-600 hover:bg-blue-700 text-white text-xs font-medium flex items-center gap-1.5"
              >
                <RotateCcw className="w-3.5 h-3.5" />
                <span>Restore</span>
              </button>
              <button
                onClick={() => onDeleteForever(selectedItems)}
                className="h-8 px-3 rounded-lg bg-red-600 hover:bg-red-700 text-white text-xs font-medium flex items-center gap-1.5"
              >
                <Trash2 className="w-3.5 h-3.5" />
                <span>Delete forever</span>
              </button>
            </>
          ) : (
            <button
              onClick={onEmptyTrash}
              disabled={items.length === 0}
              className="h-8 px-3 rounded-lg border border-red-300 dark:border-red-900 text-red-600 dark:text-red-400 hover:bg-red-50 dark:hover:bg-red-950/40 disabled:opacity-40 disabled:cursor-not-allowed text-xs font-medium flex items-center gap-1.5"
            >
              <Trash2 className="w-3.5 h-3.5" />
              <span>Empty Trash</span>
            </button>
          )}
        </div>
      </div>

      {items.length === 0 ? (
        <div className="flex-1 flex flex-col items-center justify-center py-24 px-4 text-center">
          <div className="w-16 h-16 rounded-2xl bg-zinc-200/70 dark:bg-zinc-800/80 flex items-center justify-center mb-4">
            <Trash2 className="w-8 h-8 text-zinc-400" />
          </div>
          <h2 className="text-base font-medium text-zinc-700 dark:text-zinc-300">
            Trash is empty
          </h2>
          <p className="text-xs text-zinc-500 dark:text-zinc-400 mt-1.5 max-w-xs">
            Deleted files and folders are moved here before permanent removal.
          </p>
        </div>
      ) : (
        <div className="w-full flex-1 min-h-0 overflow-auto pb-20">
          <table className="w-full border-collapse text-sm">
            <thead>
              <tr className="border-b border-zinc-200 dark:border-zinc-800 text-left text-xs font-medium text-zinc-500 dark:text-zinc-400 select-none">
                <th className="w-10 pl-4 pr-2 py-2.5">
                  <input
                    type="checkbox"
                    checked={allSelected}
                    onChange={onToggleSelectAll}
                    className="w-4 h-4 rounded border-zinc-300 dark:border-zinc-600 accent-blue-600 cursor-pointer"
                    aria-label="Select all trash items"
                  />
                </th>
                <th className="py-2.5 pr-3">Name</th>
                <th className="py-2.5 px-3 hidden sm:table-cell">Original Location</th>
                <th className="w-24 py-2.5 px-3 hidden md:table-cell">Size</th>
                <th className="w-40 py-2.5 px-3 hidden lg:table-cell">Deleted</th>
                <th className="w-28 py-2.5 pr-4 text-right">Actions</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-zinc-100 dark:divide-zinc-800/70">
              {items.map((item) => {
                const isSelected = selectedIds.has(item.id);
                const parent =
                  item.originalPath.slice(0, item.originalPath.lastIndexOf('/')) || '/';
                return (
                  <tr
                    key={item.id}
                    onClick={() => onToggleSelect(item.id)}
                    className={`group select-none transition-colors cursor-pointer ${
                      isSelected
                        ? 'bg-blue-50/80 dark:bg-blue-950/35'
                        : 'hover:bg-zinc-100/80 dark:hover:bg-zinc-900/80'
                    }`}
                  >
                    <td
                      className="pl-4 pr-2 py-2.5"
                      onClick={(e) => {
                        e.stopPropagation();
                        onToggleSelect(item.id);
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
                    <td className="py-2.5 pr-3 max-w-0">
                      <div className="flex items-center gap-3 min-w-0">
                        <FileIcon
                          category={item.category}
                          extension={item.extension}
                          className="w-5 h-5 shrink-0 opacity-75"
                        />
                        <div className="min-w-0">
                          <span
                            className="block truncate font-medium text-zinc-900 dark:text-zinc-100"
                            title={item.name}
                          >
                            {item.name}
                          </span>
                          <span className="block sm:hidden truncate text-[11px] text-zinc-400">
                            {parent}
                          </span>
                        </div>
                      </div>
                    </td>
                    <td className="py-2.5 px-3 text-xs text-zinc-500 dark:text-zinc-400 font-mono truncate max-w-[220px] hidden sm:table-cell">
                      {parent}
                    </td>
                    <td className="py-2.5 px-3 text-zinc-500 dark:text-zinc-400 tabular-nums hidden md:table-cell">
                      {item.isDir && item.size === 0 ? '—' : formatBytes(item.size)}
                    </td>
                    <td className="py-2.5 px-3 text-zinc-500 dark:text-zinc-400 whitespace-nowrap hidden lg:table-cell">
                      {formatDate(item.deletedAt)}
                    </td>
                    <td
                      className="py-2.5 pr-4 text-right whitespace-nowrap"
                      onClick={(e) => e.stopPropagation()}
                    >
                      <div className="inline-flex items-center gap-1">
                        <button
                          onClick={() => onRestore([item.id])}
                          className="p-1.5 rounded-md text-zinc-500 hover:text-blue-600 dark:hover:text-blue-400 hover:bg-zinc-200/70 dark:hover:bg-zinc-800"
                          title="Restore"
                          aria-label={`Restore ${item.name}`}
                        >
                          <RotateCcw className="w-4 h-4" />
                        </button>
                        <button
                          onClick={() => onDeleteForever([item])}
                          className="p-1.5 rounded-md text-zinc-500 hover:text-red-600 dark:hover:text-red-400 hover:bg-red-50 dark:hover:bg-red-950/30"
                          title="Delete forever"
                          aria-label={`Delete ${item.name} forever`}
                        >
                          <Trash2 className="w-4 h-4" />
                        </button>
                      </div>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      )}
    </div>
  );
}
