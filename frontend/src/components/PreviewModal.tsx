import { useCallback, useEffect, useRef, useState } from 'react';
import {
  ChevronLeft,
  ChevronRight,
  Download,
  ExternalLink,
  Loader2,
  Pencil,
  Save,
  X,
  ZoomIn,
  ZoomOut,
} from 'lucide-react';
import { formatBytes } from '../api';
import type { FileItem } from '../types';
import { CodeEditor } from './CodeEditor';
import { FileIcon } from './FileIcon';

interface PreviewModalProps {
  item: FileItem;
  previewUrl: string;
  downloadUrl: string;
  fetchText: () => Promise<string>;
  canEdit?: boolean;
  initialEditing?: boolean;
  onSave?: (content: string) => Promise<void>;
  onClose: () => void;
  onPrev?: () => void;
  onNext?: () => void;
}

function renderSimpleMarkdown(md: string): string {
  const esc = (s: string) =>
    s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
  const lines = md.split('\n');
  let inCode = false;
  const out: string[] = [];

  for (const raw of lines) {
    if (raw.trimStart().startsWith('```')) {
      if (!inCode) {
        inCode = true;
        out.push('<pre class="p-3 rounded-lg bg-zinc-100 dark:bg-zinc-800 overflow-x-auto text-xs font-mono my-2"><code>');
      } else {
        inCode = false;
        out.push('</code></pre>');
      }
      continue;
    }
    if (inCode) {
      out.push(`${esc(raw)}\n`);
      continue;
    }
    const line = esc(raw)
      .replace(/\*\*(.+?)\*\*/g, '<strong>$1</strong>')
      .replace(/`([^`]+)`/g, '<code class="px-1 py-0.5 rounded bg-zinc-100 dark:bg-zinc-800 font-mono text-[0.9em]">$1</code>');

    if (line.startsWith('### ')) {
      out.push(`<h3 class="text-base font-semibold mt-4 mb-1.5">${line.slice(4)}</h3>`);
    } else if (line.startsWith('## ')) {
      out.push(`<h2 class="text-lg font-semibold mt-5 mb-2 border-b border-zinc-200 dark:border-zinc-700 pb-1">${line.slice(3)}</h2>`);
    } else if (line.startsWith('# ')) {
      out.push(`<h1 class="text-xl font-bold mt-3 mb-2.5">${line.slice(2)}</h1>`);
    } else if (/^[-*]\s+/.test(line)) {
      out.push(`<li class="ml-5 list-disc my-0.5">${line.replace(/^[-*]\s+/, '')}</li>`);
    } else if (line.trim() === '') {
      out.push('<div class="h-2"></div>');
    } else {
      out.push(`<p class="my-1 leading-relaxed">${line}</p>`);
    }
  }
  if (inCode) out.push('</code></pre>');
  return out.join('\n');
}

export function PreviewModal({
  item,
  previewUrl,
  downloadUrl,
  fetchText,
  canEdit = false,
  initialEditing = false,
  onSave,
  onClose,
  onPrev,
  onNext,
}: PreviewModalProps) {
  const [textContent, setTextContent] = useState<string | null>(null);
  const [textLoading, setTextLoading] = useState(false);
  const [textError, setTextError] = useState<string | null>(null);
  const [zoom, setZoom] = useState(1);
  const [mdRendered, setMdRendered] = useState(true);
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState('');
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState<string | null>(null);
  const appliedInitialEditPathRef = useRef<string | null>(null);

  const isMarkdown = item.extension.toLowerCase() === 'md' || item.extension.toLowerCase() === 'markdown';
  const isDirty = editing && textContent !== null && draft !== textContent;

  const confirmDiscard = useCallback(() => {
    if (!isDirty) return true;
    return window.confirm('Discard unsaved changes?');
  }, [isDirty]);

  const requestClose = useCallback(() => {
    if (confirmDiscard()) onClose();
  }, [confirmDiscard, onClose]);

  const requestNavigate = useCallback(
    (fn: () => void) => {
      if (confirmDiscard()) fn();
    },
    [confirmDiscard]
  );

  const handleSave = useCallback(async () => {
    if (!onSave || saving) return;
    setSaving(true);
    setSaveError(null);
    try {
      await onSave(draft);
      setTextContent(draft);
      setEditing(false);
    } catch (err) {
      setSaveError(err instanceof Error ? err.message : 'Failed to save file');
    } finally {
      setSaving(false);
    }
  }, [draft, onSave, saving]);

  useEffect(() => {
    setZoom(1);
    setTextContent(null);
    setTextError(null);
    setEditing(false);
    setDraft('');
    setSaveError(null);

    if (item.category === 'text') {
      if (item.size > 5 * 1024 * 1024) {
        setTextError('File is too large for inline text preview (> 5 MB). Please download it.');
        return;
      }
      setTextLoading(true);
      let cancelled = false;
      fetchText()
        .then((txt) => {
          if (!cancelled) {
            setTextContent(txt);
            if (
              initialEditing &&
              canEdit &&
              appliedInitialEditPathRef.current !== item.path
            ) {
              appliedInitialEditPathRef.current = item.path;
              setDraft(txt);
              setEditing(true);
            }
          }
        })
        .catch((err) => {
          if (!cancelled) setTextError(err?.message || 'Unable to load preview');
        })
        .finally(() => {
          if (!cancelled) setTextLoading(false);
        });
      return () => {
        cancelled = true;
      };
    }
  }, [item, fetchText, initialEditing, canEdit]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (editing) {
        if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 's') {
          e.preventDefault();
          void handleSave();
        } else if (e.key === 'Escape') {
          e.preventDefault();
          if (confirmDiscard()) {
            setEditing(false);
            setSaveError(null);
          }
        }
        return;
      }
      if (e.key === 'Escape') requestClose();
      else if (e.key === 'ArrowLeft' && onPrev) requestNavigate(onPrev);
      else if (e.key === 'ArrowRight' && onNext) requestNavigate(onNext);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [editing, handleSave, confirmDiscard, requestClose, requestNavigate, onPrev, onNext]);

  return (
    <div
      role="dialog"
      aria-modal="true"
      className="fixed inset-0 z-50 bg-black/80 backdrop-blur-sm flex flex-col"
      onClick={requestClose}
    >
      {/* Top Bar */}
      <div
        className="h-14 px-4 flex items-center justify-between gap-3 bg-zinc-950/90 border-b border-zinc-800 text-zinc-100 shrink-0"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="flex items-center gap-2.5 min-w-0">
          <FileIcon category={item.category} extension={item.extension} className="w-5 h-5 shrink-0" />
          <div className="min-w-0">
            <div className="text-sm font-medium truncate">{item.name}</div>
            <div className="text-[11px] text-zinc-400">
              {formatBytes(item.size)} · {item.mimeType}
            </div>
          </div>
        </div>

        <div className="flex items-center gap-1.5 shrink-0">
          {item.category === 'image' && (
            <div className="hidden sm:flex items-center gap-1 mr-1">
              <button
                onClick={() => setZoom((z) => Math.max(0.5, z - 0.25))}
                className="p-2 rounded-lg hover:bg-zinc-800 text-zinc-300"
                title="Zoom out"
              >
                <ZoomOut className="w-4 h-4" />
              </button>
              <span className="text-xs text-zinc-400 w-11 text-center tabular-nums">
                {Math.round(zoom * 100)}%
              </span>
              <button
                onClick={() => setZoom((z) => Math.min(3, z + 0.25))}
                className="p-2 rounded-lg hover:bg-zinc-800 text-zinc-300"
                title="Zoom in"
              >
                <ZoomIn className="w-4 h-4" />
              </button>
            </div>
          )}

          {isMarkdown && textContent !== null && !editing && (
            <button
              onClick={() => setMdRendered((r) => !r)}
              className="px-2.5 py-1.5 rounded-lg text-xs font-medium bg-zinc-800 hover:bg-zinc-700 text-zinc-200"
            >
              {mdRendered ? 'Raw' : 'Rendered'}
            </button>
          )}

          {item.category === 'text' && canEdit && onSave && textContent !== null && !editing && (
            <button
              onClick={() => {
                setDraft(textContent);
                setSaveError(null);
                setEditing(true);
              }}
              className="px-2.5 py-1.5 rounded-lg text-xs font-medium bg-zinc-800 hover:bg-zinc-700 text-zinc-100 flex items-center gap-1.5"
            >
              <Pencil className="w-3.5 h-3.5" />
              <span>Edit</span>
            </button>
          )}

          {editing && (
            <>
              <button
                onClick={() => {
                  setEditing(false);
                  setSaveError(null);
                }}
                disabled={saving}
                className="px-2.5 py-1.5 rounded-lg text-xs font-medium bg-zinc-800 hover:bg-zinc-700 text-zinc-200 disabled:opacity-50"
              >
                Cancel
              </button>
              <button
                onClick={() => void handleSave()}
                disabled={saving || !isDirty}
                className="px-3 py-1.5 rounded-lg text-xs font-medium bg-emerald-600 hover:bg-emerald-700 text-white flex items-center gap-1.5 disabled:opacity-50"
              >
                {saving ? (
                  <Loader2 className="w-3.5 h-3.5 animate-spin" />
                ) : (
                  <Save className="w-3.5 h-3.5" />
                )}
                <span>{saving ? 'Saving...' : 'Save'}</span>
              </button>
            </>
          )}

          <a
            href={previewUrl}
            target="_blank"
            rel="noopener noreferrer"
            className="p-2 rounded-lg hover:bg-zinc-800 text-zinc-300 hidden sm:inline-flex"
            title="Open in new tab"
          >
            <ExternalLink className="w-4 h-4" />
          </a>

          <a
            href={downloadUrl}
            className="px-3 py-1.5 rounded-lg bg-blue-600 hover:bg-blue-700 text-white text-xs font-medium flex items-center gap-1.5"
          >
            <Download className="w-3.5 h-3.5" />
            <span className="hidden sm:inline">Download</span>
          </a>

          <button
            onClick={requestClose}
            className="p-2 rounded-lg hover:bg-zinc-800 text-zinc-300"
            title="Close (Esc)"
          >
            <X className="w-5 h-5" />
          </button>
        </div>
      </div>

      {/* Content Area */}
      <div className="flex-1 relative flex items-center justify-center p-4 overflow-auto min-h-0">
        {onPrev && (
          <button
            onClick={(e) => {
              e.stopPropagation();
              requestNavigate(onPrev);
            }}
            className="fixed left-3 top-1/2 -translate-y-1/2 z-10 w-10 h-10 rounded-full bg-zinc-900/80 hover:bg-zinc-800 border border-zinc-700 text-white flex items-center justify-center shadow-lg"
            aria-label="Previous file"
          >
            <ChevronLeft className="w-5 h-5" />
          </button>
        )}

        {onNext && (
          <button
            onClick={(e) => {
              e.stopPropagation();
              requestNavigate(onNext);
            }}
            className="fixed right-3 top-1/2 -translate-y-1/2 z-10 w-10 h-10 rounded-full bg-zinc-900/80 hover:bg-zinc-800 border border-zinc-700 text-white flex items-center justify-center shadow-lg"
            aria-label="Next file"
          >
            <ChevronRight className="w-5 h-5" />
          </button>
        )}

        <div
          className="w-full h-full flex items-center justify-center"
          onClick={(e) => e.stopPropagation()}
        >
          {item.category === 'image' && (
            <div className="max-w-full max-h-full overflow-auto flex items-center justify-center">
              <img
                src={previewUrl}
                alt={item.name}
                style={{ transform: `scale(${zoom})`, transformOrigin: 'center center' }}
                className="max-w-full max-h-[82vh] object-contain rounded-lg shadow-2xl transition-transform duration-150"
              />
            </div>
          )}

          {item.category === 'video' && (
            <video
              key={previewUrl}
              src={previewUrl}
              controls
              autoPlay
              className="max-w-full max-h-[82vh] rounded-lg shadow-2xl bg-black"
            />
          )}

          {item.category === 'audio' && (
            <div className="w-full max-w-md rounded-2xl bg-zinc-900 border border-zinc-800 p-8 flex flex-col items-center gap-6 shadow-2xl">
              <div className="w-20 h-20 rounded-2xl bg-pink-500/15 flex items-center justify-center">
                <FileIcon category="audio" extension={item.extension} className="w-10 h-10" />
              </div>
              <div className="text-center">
                <div className="text-white font-medium break-all">{item.name}</div>
                <div className="text-xs text-zinc-400 mt-1">{formatBytes(item.size)}</div>
              </div>
              <audio key={previewUrl} src={previewUrl} controls autoPlay className="w-full" />
            </div>
          )}

          {item.category === 'pdf' && (
            <iframe
              src={previewUrl}
              title={item.name}
              className="w-full max-w-5xl h-[85vh] rounded-lg bg-white shadow-2xl"
            />
          )}

          {item.category === 'text' && (
            <div className="w-full max-w-4xl max-h-[84vh] overflow-auto rounded-xl bg-white dark:bg-zinc-900 text-zinc-900 dark:text-zinc-100 border border-zinc-200 dark:border-zinc-800 shadow-2xl p-5 flex flex-col">
              {textLoading ? (
                <div className="flex items-center justify-center py-16 text-zinc-500 gap-2">
                  <Loader2 className="w-5 h-5 animate-spin" />
                  Loading preview...
                </div>
              ) : textError ? (
                <div className="text-center py-12 text-red-500 text-sm">{textError}</div>
              ) : editing ? (
                <div className="flex flex-col gap-2">
                  {saveError && (
                    <div className="px-3 py-2 rounded-lg text-xs bg-red-50 dark:bg-red-950/50 text-red-600 dark:text-red-300 border border-red-200 dark:border-red-900">
                      {saveError}
                    </div>
                  )}
                  <CodeEditor
                    value={draft}
                    filename={item.name}
                    extension={item.extension}
                    onChange={setDraft}
                    ariaLabel="File editor"
                  />
                  <div className="text-[11px] text-zinc-500 flex items-center justify-between px-0.5">
                    <span>{isDirty ? 'Unsaved changes' : 'No changes'}</span>
                  </div>
                </div>
              ) : isMarkdown && mdRendered ? (
                <div
                  className="text-sm max-w-none"
                  dangerouslySetInnerHTML={{ __html: renderSimpleMarkdown(textContent || '') }}
                />
              ) : (
                <CodeEditor
                  value={textContent || ''}
                  filename={item.name}
                  extension={item.extension}
                  readOnly
                />
              )}
            </div>
          )}

          {!['image', 'video', 'audio', 'pdf', 'text'].includes(item.category) && (
            <div className="w-full max-w-sm rounded-2xl bg-zinc-900 border border-zinc-800 p-8 text-center text-zinc-200 shadow-2xl">
              <div className="flex justify-center mb-4">
                <FileIcon category={item.category} extension={item.extension} className="w-12 h-12" />
              </div>
              <div className="font-medium break-all mb-1">{item.name}</div>
              <div className="text-xs text-zinc-400 mb-6">{formatBytes(item.size)}</div>
              <p className="text-xs text-zinc-400 mb-5">
                Preview isn&apos;t available for this file type.
              </p>
              <a
                href={downloadUrl}
                className="inline-flex items-center gap-2 px-4 py-2 rounded-lg bg-blue-600 hover:bg-blue-700 text-white text-sm font-medium"
              >
                <Download className="w-4 h-4" />
                Download file
              </a>
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
