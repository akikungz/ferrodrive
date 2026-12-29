import { Check, MoreHorizontal, Star } from 'lucide-react';
import { useState } from 'react';
import { api, formatBytes } from '../api';
import type { FileItem } from '../types';
import { FileIcon } from './FileIcon';

interface FileGridViewProps {
  items: FileItem[];
  selectedPaths: Set<string>;
  onToggleSelect: (path: string, event: React.MouseEvent) => void;
  onOpenItem: (item: FileItem) => void;
  onToggleStar?: (item: FileItem) => void;
  onContextMenu: (e: React.MouseEvent, item: FileItem) => void;
  showParentPath?: boolean;
}

function GridThumbnail({ item }: { item: FileItem }) {
  const [failed, setFailed] = useState(false);

  if (item.category === 'image' && !failed) {
    const src =
      item.extension.toLowerCase() === 'svg'
        ? api.previewUrl(item.path)
        : api.thumbnailUrl(item.path, 400);
    return (
      <img
        src={src}
        alt={item.name}
        loading="lazy"
        onError={() => setFailed(true)}
        className="w-full h-full object-cover"
      />
    );
  }

  return (
    <div className="w-full h-full flex items-center justify-center">
      <FileIcon category={item.category} extension={item.extension} className="w-11 h-11" />
    </div>
  );
}

export function FileGridView({
  items,
  selectedPaths,
  onToggleSelect,
  onOpenItem,
  onToggleStar,
  onContextMenu,
  showParentPath = false,
}: FileGridViewProps) {
  return (
    <div className="p-3 sm:p-5 grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6 2xl:grid-cols-7 gap-3">
      {items.map((item) => {
        const isSelected = selectedPaths.has(item.path);
        return (
          <div
            key={item.path}
            onClick={(e) => onToggleSelect(item.path, e)}
            onDoubleClick={() => onOpenItem(item)}
            onContextMenu={(e) => onContextMenu(e, item)}
            className={`group relative rounded-xl border overflow-hidden select-none cursor-pointer transition-all ${
              isSelected
                ? 'border-blue-500 bg-blue-50/70 dark:bg-blue-950/30 ring-2 ring-blue-500/30'
                : 'border-zinc-200 dark:border-zinc-800 bg-white dark:bg-zinc-900 hover:border-zinc-300 dark:hover:border-zinc-700 hover:shadow-sm'
            }`}
          >
            {/* Selection indicator */}
            <div
              onClick={(e) => {
                e.stopPropagation();
                onToggleSelect(item.path, e);
              }}
              className={`absolute top-2 left-2 z-10 w-5 h-5 rounded-md border flex items-center justify-center transition-opacity ${
                isSelected
                  ? 'bg-blue-600 border-blue-600 text-white opacity-100'
                  : 'bg-white/90 dark:bg-zinc-900/90 border-zinc-300 dark:border-zinc-600 opacity-0 group-hover:opacity-100'
              }`}
            >
              {isSelected && <Check className="w-3.5 h-3.5" />}
            </div>

            {/* More button */}
            <button
              onClick={(e) => {
                e.stopPropagation();
                onContextMenu(e, item);
              }}
              className="absolute top-2 right-2 z-10 p-1 rounded-md bg-white/90 dark:bg-zinc-900/90 border border-zinc-200 dark:border-zinc-700 text-zinc-600 dark:text-zinc-300 opacity-0 group-hover:opacity-100 hover:bg-white dark:hover:bg-zinc-800 transition-opacity"
              aria-label="More actions"
            >
              <MoreHorizontal className="w-3.5 h-3.5" />
            </button>

            {/* Preview / Icon Area */}
            <div className="aspect-[4/3] bg-zinc-100/80 dark:bg-zinc-800/50 overflow-hidden">
              <GridThumbnail item={item} />
            </div>

            {/* Label */}
            <div className="px-2.5 py-2 border-t border-zinc-100 dark:border-zinc-800">
              <div className="flex items-center gap-1 min-w-0">
                <div className="text-xs font-medium truncate flex-1" title={item.name}>
                  {item.name}
                </div>
                {onToggleStar && item.starred !== undefined && (
                  <button
                    onClick={(e) => {
                      e.stopPropagation();
                      onToggleStar(item);
                    }}
                    className={`p-0.5 rounded shrink-0 transition-opacity ${
                      item.starred
                        ? 'text-amber-500 opacity-100'
                        : 'text-zinc-400 opacity-0 group-hover:opacity-100 hover:text-amber-500'
                    }`}
                    title={item.starred ? 'Remove from Starred' : 'Add to Starred'}
                    aria-label={item.starred ? `Unstar ${item.name}` : `Star ${item.name}`}
                  >
                    <Star className="w-3.5 h-3.5" fill={item.starred ? 'currentColor' : 'none'} />
                  </button>
                )}
              </div>
              <div className="text-[11px] text-zinc-500 dark:text-zinc-400 mt-0.5 truncate">
                {showParentPath
                  ? item.path.slice(0, item.path.lastIndexOf('/')) || '/'
                  : item.isDir
                  ? 'Folder'
                  : formatBytes(item.size)}
              </div>
            </div>
          </div>
        );
      })}
    </div>
  );
}
