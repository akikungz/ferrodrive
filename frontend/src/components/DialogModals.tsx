import { useEffect, useRef, useState } from 'react';
import { AlertTriangle, Loader2, X } from 'lucide-react';

interface TextPromptModalProps {
  title: string;
  label: string;
  initialValue?: string;
  placeholder?: string;
  submitLabel: string;
  quickExtensions?: string[];
  onSubmit: (value: string) => Promise<void>;
  onClose: () => void;
}

export function TextPromptModal({
  title,
  label,
  initialValue = '',
  placeholder = '',
  submitLabel,
  quickExtensions,
  onSubmit,
  onClose,
}: TextPromptModalProps) {
  const [value, setValue] = useState(initialValue);
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    inputRef.current?.focus();
    if (initialValue) {
      const dotIdx = initialValue.lastIndexOf('.');
      if (dotIdx > 0) {
        inputRef.current?.setSelectionRange(0, dotIdx);
      } else {
        inputRef.current?.select();
      }
    }
  }, [initialValue]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [onClose]);

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    const trimmed = value.trim();
    if (!trimmed) {
      setError('Name cannot be empty');
      return;
    }
    setSubmitting(true);
    setError(null);
    try {
      await onSubmit(trimmed);
      onClose();
    } catch (err: unknown) {
      setError(err instanceof Error ? err.message : 'Operation failed');
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div
      className="fixed inset-0 z-50 bg-black/50 backdrop-blur-xs flex items-center justify-center p-4"
      onClick={onClose}
    >
      <form
        role="dialog"
        aria-modal="true"
        onSubmit={handleSubmit}
        className="w-full max-w-sm rounded-2xl border border-zinc-200 dark:border-zinc-700 bg-white dark:bg-zinc-900 shadow-2xl overflow-hidden"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="px-5 py-3.5 border-b border-zinc-200 dark:border-zinc-800 flex items-center justify-between">
          <h2 className="font-semibold text-sm">{title}</h2>
          <button
            type="button"
            onClick={onClose}
            className="p-1 rounded-lg text-zinc-500 hover:bg-zinc-100 dark:hover:bg-zinc-800"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-5 space-y-3">
          <label className="block">
            <span className="text-xs text-zinc-600 dark:text-zinc-400">{label}</span>
            <input
              ref={inputRef}
              type="text"
              value={value}
              onChange={(e) => setValue(e.target.value)}
              placeholder={placeholder}
              className="mt-1.5 w-full h-10 px-3 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950 focus:outline-none focus:border-blue-500"
            />
          </label>
          {quickExtensions && quickExtensions.length > 0 && (
            <div className="flex items-center gap-1.5 flex-wrap">
              <span className="text-[11px] text-zinc-400">Type:</span>
              {quickExtensions.map((ext) => (
                <button
                  key={ext}
                  type="button"
                  onClick={() => {
                    setValue((prev) => {
                      const trimmed = prev.trim() || 'untitled';
                      const dot = trimmed.lastIndexOf('.');
                      const stem = dot > 0 ? trimmed.slice(0, dot) : trimmed;
                      return `${stem}${ext}`;
                    });
                    inputRef.current?.focus();
                  }}
                  className="px-2 py-0.5 rounded-md text-[11px] font-mono border border-zinc-200 dark:border-zinc-700 hover:bg-zinc-100 dark:hover:bg-zinc-800 text-zinc-600 dark:text-zinc-300"
                >
                  {ext}
                </button>
              ))}
            </div>
          )}
          {error && <div className="text-xs text-red-600 dark:text-red-400">{error}</div>}
        </div>

        <div className="px-5 py-3 border-t border-zinc-200 dark:border-zinc-800 flex justify-end gap-2">
          <button
            type="button"
            onClick={onClose}
            className="h-9 px-3.5 rounded-lg text-sm font-medium hover:bg-zinc-100 dark:hover:bg-zinc-800"
          >
            Cancel
          </button>
          <button
            type="submit"
            disabled={submitting}
            className="h-9 px-4 rounded-lg bg-blue-600 hover:bg-blue-700 disabled:opacity-60 text-white text-sm font-medium flex items-center gap-1.5"
          >
            {submitting && <Loader2 className="w-4 h-4 animate-spin" />}
            {submitLabel}
          </button>
        </div>
      </form>
    </div>
  );
}

interface ConfirmDeleteModalProps {
  names: string[];
  mode?: 'trash' | 'permanent' | 'leave-share';
  title?: string;
  description?: string;
  confirmLabel?: string;
  onConfirm: () => Promise<void>;
  onClose: () => void;
}

export function ConfirmDeleteModal({
  names,
  mode = 'trash',
  title,
  description,
  confirmLabel,
  onConfirm,
  onClose,
}: ConfirmDeleteModalProps) {
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && !submitting) onClose();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [onClose, submitting]);

  const handleConfirm = async () => {
    setSubmitting(true);
    setError(null);
    try {
      await onConfirm();
      onClose();
    } catch (err: unknown) {
      setError(err instanceof Error ? err.message : 'Operation failed');
    } finally {
      setSubmitting(false);
    }
  };

  const targetLabel = names.length === 1 ? `"${names[0]}"` : `${names.length} items`;
  const heading =
    title ||
    (mode === 'permanent'
      ? `Delete ${targetLabel} permanently?`
      : mode === 'leave-share'
      ? `Remove ${targetLabel} from Shared with me?`
      : `Move ${targetLabel} to Trash?`);
  const body =
    description ||
    (mode === 'permanent'
      ? 'This permanently removes the files from disk and cannot be undone.'
      : mode === 'leave-share'
      ? "Removes your access without deleting the owner's original files."
      : 'Moved items can be restored from Trash. Any active share links pointing to them will be revoked.');
  const buttonText =
    confirmLabel ||
    (mode === 'permanent'
      ? 'Delete forever'
      : mode === 'leave-share'
      ? 'Remove'
      : 'Move to Trash');

  return (
    <div
      className="fixed inset-0 z-50 bg-black/50 backdrop-blur-xs flex items-center justify-center p-4"
      onClick={onClose}
    >
      <div
        role="dialog"
        aria-modal="true"
        className="w-full max-w-sm rounded-2xl border border-zinc-200 dark:border-zinc-700 bg-white dark:bg-zinc-900 shadow-2xl overflow-hidden"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="p-5 flex items-start gap-3">
          <div
            className={`w-10 h-10 rounded-full flex items-center justify-center shrink-0 ${
              mode === 'trash'
                ? 'bg-amber-100 dark:bg-amber-950/50 text-amber-600 dark:text-amber-400'
                : 'bg-red-100 dark:bg-red-950/50 text-red-600 dark:text-red-400'
            }`}
          >
            <AlertTriangle className="w-5 h-5" />
          </div>
          <div className="min-w-0">
            <h2 className="font-semibold text-sm">{heading}</h2>
            <p className="text-xs text-zinc-500 dark:text-zinc-400 mt-1.5 leading-relaxed">
              {body}
            </p>
            {names.length > 1 && (
              <ul className="mt-2 max-h-28 overflow-y-auto text-xs text-zinc-600 dark:text-zinc-300 space-y-0.5 list-disc pl-4">
                {names.map((n, idx) => (
                  <li key={`${idx}-${n}`} className="truncate">
                    {n}
                  </li>
                ))}
              </ul>
            )}
            {error && (
              <div className="mt-2 text-xs text-red-600 dark:text-red-400">{error}</div>
            )}
          </div>
        </div>

        <div className="px-5 py-3 border-t border-zinc-200 dark:border-zinc-800 flex justify-end gap-2">
          <button
            type="button"
            onClick={onClose}
            className="h-9 px-3.5 rounded-lg text-sm font-medium hover:bg-zinc-100 dark:hover:bg-zinc-800"
          >
            Cancel
          </button>
          <button
            type="button"
            onClick={handleConfirm}
            disabled={submitting}
            className="h-9 px-4 rounded-lg bg-red-600 hover:bg-red-700 disabled:opacity-60 text-white text-sm font-medium flex items-center gap-1.5"
          >
            {submitting && <Loader2 className="w-4 h-4 animate-spin" />}
            {buttonText}
          </button>
        </div>
      </div>
    </div>
  );
}
