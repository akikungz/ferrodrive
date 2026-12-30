import { useEffect, useRef } from 'react';
import {
  Copy,
  Download,
  Eye,
  FilePlus2,
  FolderInput,
  FolderOpen,
  FolderPlus,
  Info,
  Link2,
  Pencil,
  Star,
  Trash2,
  Upload,
} from 'lucide-react';
import type { FileItem } from '../types';

export interface ContextMenuState {
  x: number;
  y: number;
  item: FileItem | null;
}

interface ContextMenuProps {
  menu: ContextMenuState | null;
  selectedCount: number;
  onClose: () => void;
  onOpen: (item: FileItem) => void;
  onDownload: () => void;
  onShare: (item: FileItem) => void;
  onDetails?: (item: FileItem) => void;
  onToggleStar?: (item: FileItem) => void;
  onRename: (item: FileItem) => void;
  onMove: () => void;
  onCopy: () => void;
  onDelete: () => void;
  onNewFile: () => void;
  onNewFolder: () => void;
  onUploadFiles: () => void;
}

export function ContextMenu({
  menu,
  selectedCount,
  onClose,
  onOpen,
  onDownload,
  onShare,
  onDetails,
  onToggleStar,
  onRename,
  onMove,
  onCopy,
  onDelete,
  onNewFile,
  onNewFolder,
  onUploadFiles,
}: ContextMenuProps) {
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!menu) return;
    const handleClick = (e: MouseEvent) => {
      if (ref.current && !ref.current.contains(e.target as Node)) onClose();
    };
    const handleEsc = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    document.addEventListener('mousedown', handleClick);
    document.addEventListener('keydown', handleEsc);
    return () => {
      document.removeEventListener('mousedown', handleClick);
      document.removeEventListener('keydown', handleEsc);
    };
  }, [menu, onClose]);

  if (!menu) return null;

  const left = Math.min(menu.x, window.innerWidth - 210);
  const top = Math.min(menu.y, window.innerHeight - 300);

  return (
    <div
      ref={ref}
      style={{ left: Math.max(8, left), top: Math.max(8, top) }}
      className="fixed z-50 w-48 rounded-xl border border-zinc-200 dark:border-zinc-700 bg-white dark:bg-zinc-900 shadow-xl py-1.5 text-sm"
    >
      {menu.item ? (
        <>
          <button
            onClick={() => {
              onClose();
              onOpen(menu.item!);
            }}
            className="w-full px-3 py-1.5 flex items-center gap-2.5 hover:bg-zinc-100 dark:hover:bg-zinc-800"
          >
            {menu.item.isDir ? (
              <FolderOpen className="w-4 h-4 text-zinc-500" />
            ) : (
              <Eye className="w-4 h-4 text-zinc-500" />
            )}
            <span>{menu.item.isDir ? 'Open' : 'Preview'}</span>
          </button>
          <button
            onClick={() => {
              onClose();
              onDownload();
            }}
            className="w-full px-3 py-1.5 flex items-center gap-2.5 hover:bg-zinc-100 dark:hover:bg-zinc-800"
          >
            <Download className="w-4 h-4 text-zinc-500" />
            <span>{selectedCount > 1 || menu.item.isDir ? 'Download ZIP' : 'Download'}</span>
          </button>
          {selectedCount <= 1 && (
            <button
              onClick={() => {
                onClose();
                onShare(menu.item!);
              }}
              className="w-full px-3 py-1.5 flex items-center gap-2.5 hover:bg-zinc-100 dark:hover:bg-zinc-800"
            >
              <Link2 className="w-4 h-4 text-zinc-500" />
              <span>Share</span>
            </button>
          )}
          {selectedCount <= 1 && onDetails && (
            <button
              onClick={() => {
                onClose();
                onDetails(menu.item!);
              }}
              className="w-full px-3 py-1.5 flex items-center gap-2.5 hover:bg-zinc-100 dark:hover:bg-zinc-800"
            >
              <Info className="w-4 h-4 text-zinc-500" />
              <span>Details</span>
            </button>
          )}
          {selectedCount <= 1 && onToggleStar && menu.item.starred !== undefined && (
            <button
              onClick={() => {
                onClose();
                onToggleStar(menu.item!);
              }}
              className="w-full px-3 py-1.5 flex items-center gap-2.5 hover:bg-zinc-100 dark:hover:bg-zinc-800"
            >
              <Star
                className={`w-4 h-4 ${menu.item.starred ? 'text-amber-500' : 'text-zinc-500'}`}
                fill={menu.item.starred ? 'currentColor' : 'none'}
              />
              <span>{menu.item.starred ? 'Unstar' : 'Star'}</span>
            </button>
          )}
          <div className="my-1 border-t border-zinc-100 dark:border-zinc-800" />
          {selectedCount <= 1 && (
            <button
              onClick={() => {
                onClose();
                onRename(menu.item!);
              }}
              className="w-full px-3 py-1.5 flex items-center gap-2.5 hover:bg-zinc-100 dark:hover:bg-zinc-800"
            >
              <Pencil className="w-4 h-4 text-zinc-500" />
              <span>Rename</span>
            </button>
          )}
          <button
            onClick={() => {
              onClose();
              onMove();
            }}
            className="w-full px-3 py-1.5 flex items-center gap-2.5 hover:bg-zinc-100 dark:hover:bg-zinc-800"
          >
            <FolderInput className="w-4 h-4 text-zinc-500" />
            <span>Move to...</span>
          </button>
          <button
            onClick={() => {
              onClose();
              onCopy();
            }}
            className="w-full px-3 py-1.5 flex items-center gap-2.5 hover:bg-zinc-100 dark:hover:bg-zinc-800"
          >
            <Copy className="w-4 h-4 text-zinc-500" />
            <span>Copy to...</span>
          </button>
          <div className="my-1 border-t border-zinc-100 dark:border-zinc-800" />
          <button
            onClick={() => {
              onClose();
              onDelete();
            }}
            className="w-full px-3 py-1.5 flex items-center gap-2.5 text-red-600 dark:text-red-400 hover:bg-red-50 dark:hover:bg-red-950/30"
          >
            <Trash2 className="w-4 h-4" />
            <span>Delete{selectedCount > 1 ? ` (${selectedCount})` : ''}</span>
          </button>
        </>
      ) : (
        <>
          <button
            onClick={() => {
              onClose();
              onNewFile();
            }}
            className="w-full px-3 py-1.5 flex items-center gap-2.5 hover:bg-zinc-100 dark:hover:bg-zinc-800"
          >
            <FilePlus2 className="w-4 h-4 text-zinc-500" />
            <span>New File</span>
          </button>
          <button
            onClick={() => {
              onClose();
              onNewFolder();
            }}
            className="w-full px-3 py-1.5 flex items-center gap-2.5 hover:bg-zinc-100 dark:hover:bg-zinc-800"
          >
            <FolderPlus className="w-4 h-4 text-zinc-500" />
            <span>New Folder</span>
          </button>
          <button
            onClick={() => {
              onClose();
              onUploadFiles();
            }}
            className="w-full px-3 py-1.5 flex items-center gap-2.5 hover:bg-zinc-100 dark:hover:bg-zinc-800"
          >
            <Upload className="w-4 h-4 text-zinc-500" />
            <span>Upload Files</span>
          </button>
        </>
      )}
    </div>
  );
}
