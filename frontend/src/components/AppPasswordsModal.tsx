import { useCallback, useEffect, useState } from 'react';
import {
  AlertTriangle,
  Check,
  Copy,
  HardDrive,
  KeyRound,
  Loader2,
  Plus,
  Trash2,
  X,
} from 'lucide-react';
import { api, formatDate } from '../api';
import type { AppPasswordDto, CreatedAppPasswordDto } from '../types';

interface AppPasswordsModalProps {
  username: string;
  onClose: () => void;
  onNotify: (type: 'success' | 'error' | 'info', msg: string) => void;
}

export function AppPasswordsModal({ username, onClose, onNotify }: AppPasswordsModalProps) {
  const [items, setItems] = useState<AppPasswordDto[]>([]);
  const [loading, setLoading] = useState(true);
  const [label, setLabel] = useState('');
  const [creating, setCreating] = useState(false);
  const [revokingId, setRevokingId] = useState<string | null>(null);
  const [newlyCreated, setNewlyCreated] = useState<CreatedAppPasswordDto | null>(null);
  const [copiedUrl, setCopiedUrl] = useState(false);
  const [copiedToken, setCopiedToken] = useState(false);

  const webdavUrl = `${window.location.origin}/dav/`;

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const res = await api.listAppPasswords();
      setItems(res.appPasswords);
    } catch (err) {
      onNotify('error', err instanceof Error ? err.message : 'Failed to load app passwords');
    } finally {
      setLoading(false);
    }
  }, [onNotify]);

  useEffect(() => {
    void load();
  }, [load]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [onClose]);

  const copyText = async (text: string, kind: 'url' | 'token') => {
    try {
      await navigator.clipboard.writeText(text);
      if (kind === 'url') {
        setCopiedUrl(true);
        setTimeout(() => setCopiedUrl(false), 1800);
      } else {
        setCopiedToken(true);
        setTimeout(() => setCopiedToken(false), 1800);
      }
      onNotify('success', kind === 'url' ? 'WebDAV URL copied' : 'App password copied');
    } catch {
      onNotify('error', 'Clipboard copy failed — copy it manually');
    }
  };

  const handleCreate = async (e: React.FormEvent) => {
    e.preventDefault();
    const trimmed = label.trim();
    if (!trimmed) return;
    setCreating(true);
    try {
      const created = await api.createAppPassword(trimmed);
      setNewlyCreated(created);
      setLabel('');
      onNotify('success', `Generated app password "${created.label}"`);
      await load();
    } catch (err) {
      onNotify('error', err instanceof Error ? err.message : 'Failed to create app password');
    } finally {
      setCreating(false);
    }
  };

  const handleRevoke = async (item: AppPasswordDto) => {
    setRevokingId(item.id);
    try {
      await api.deleteAppPassword(item.id);
      if (newlyCreated?.id === item.id) {
        setNewlyCreated(null);
      }
      setItems((prev) => prev.filter((x) => x.id !== item.id));
      onNotify('success', `Revoked "${item.label}"`);
    } catch (err) {
      onNotify('error', err instanceof Error ? err.message : 'Failed to revoke app password');
    } finally {
      setRevokingId(null);
    }
  };

  return (
    <div
      className="fixed inset-0 z-50 bg-black/50 backdrop-blur-xs flex items-center justify-center p-4"
      onClick={onClose}
    >
      <div
        className="w-full max-w-xl max-h-[90vh] flex flex-col rounded-2xl border border-zinc-200 dark:border-zinc-800 bg-white dark:bg-zinc-900 shadow-2xl overflow-hidden"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="px-5 py-4 border-b border-zinc-200 dark:border-zinc-800 flex items-center justify-between gap-3">
          <div className="flex items-center gap-2.5 min-w-0">
            <span className="w-8 h-8 rounded-lg bg-blue-100 dark:bg-blue-950/60 text-blue-600 dark:text-blue-400 flex items-center justify-center shrink-0">
              <HardDrive className="w-4 h-4" />
            </span>
            <div className="min-w-0">
              <h2 className="text-base font-semibold truncate">App Passwords &amp; WebDAV</h2>
              <p className="text-xs text-zinc-500 dark:text-zinc-400 truncate">
                Mount your Home folder natively via Finder, Explorer, GNOME, or rclone
              </p>
            </div>
          </div>
          <button
            onClick={onClose}
            className="p-1.5 rounded-lg text-zinc-500 hover:bg-zinc-100 dark:hover:bg-zinc-800"
            aria-label="Close"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="flex-1 overflow-y-auto p-5 space-y-5">
          {/* WebDAV connection info */}
          <div className="rounded-xl border border-zinc-200 dark:border-zinc-800 bg-zinc-50 dark:bg-zinc-950/50 p-3.5 space-y-2.5">
            <div className="text-xs font-medium text-zinc-600 dark:text-zinc-300">
              WebDAV Server URL
            </div>
            <div className="flex items-center gap-2">
              <code className="flex-1 px-2.5 py-1.5 rounded-lg bg-white dark:bg-zinc-900 border border-zinc-200 dark:border-zinc-700 text-xs font-mono truncate">
                {webdavUrl}
              </code>
              <button
                type="button"
                onClick={() => void copyText(webdavUrl, 'url')}
                className="h-8 px-2.5 rounded-lg border border-zinc-200 dark:border-zinc-700 bg-white dark:bg-zinc-900 hover:bg-zinc-100 dark:hover:bg-zinc-800 text-xs font-medium flex items-center gap-1.5 shrink-0"
              >
                {copiedUrl ? (
                  <>
                    <Check className="w-3.5 h-3.5 text-emerald-500" />
                    Copied
                  </>
                ) : (
                  <>
                    <Copy className="w-3.5 h-3.5" />
                    Copy
                  </>
                )}
              </button>
            </div>
            <div className="text-[11px] text-zinc-500 dark:text-zinc-400 space-y-1 leading-relaxed">
              <div>
                Username: <code className="font-mono text-zinc-700 dark:text-zinc-200">{username}</code>
                {' · '}Regular login passwords are rejected on <code className="font-mono">/dav/</code>.
              </div>
              <div>
                macOS Finder: <strong>Go → Connect to Server (Cmd+K)</strong> · Windows:{' '}
                <strong>Map network drive</strong> · Linux: <strong>davs:// / rclone webdav</strong>.
              </div>
            </div>
          </div>

          {/* Create form */}
          <form onSubmit={handleCreate} className="space-y-2">
            <label className="block text-xs font-medium text-zinc-700 dark:text-zinc-300">
              Generate new app password
            </label>
            <div className="flex items-center gap-2">
              <input
                type="text"
                value={label}
                onChange={(e) => setLabel(e.target.value)}
                maxLength={80}
                placeholder="e.g. MacBook Finder, rclone"
                aria-label="App password label"
                className="flex-1 h-9 px-3 rounded-lg border border-zinc-200 dark:border-zinc-700 bg-white dark:bg-zinc-950 text-sm focus:outline-none focus:border-blue-500"
              />
              <button
                type="submit"
                disabled={creating || !label.trim()}
                className="h-9 px-3.5 rounded-lg bg-blue-600 hover:bg-blue-700 disabled:opacity-50 text-white text-sm font-medium flex items-center gap-1.5 shrink-0"
              >
                {creating ? (
                  <Loader2 className="w-4 h-4 animate-spin" />
                ) : (
                  <Plus className="w-4 h-4" />
                )}
                Generate
              </button>
            </div>
          </form>

          {/* Show-once token banner */}
          {newlyCreated && (
            <div className="rounded-xl border border-amber-300 dark:border-amber-700/70 bg-amber-50 dark:bg-amber-950/30 p-3.5 space-y-2.5">
              <div className="flex items-start gap-2 text-amber-800 dark:text-amber-300">
                <AlertTriangle className="w-4 h-4 mt-0.5 shrink-0" />
                <div className="text-xs leading-relaxed">
                  Save this app password for <strong>{newlyCreated.label}</strong> now. For your
                  security, it will <strong>not be shown again</strong>.
                </div>
              </div>
              <div className="flex items-center gap-2">
                <code
                  data-testid="new-app-password-token"
                  className="flex-1 px-2.5 py-2 rounded-lg bg-white dark:bg-zinc-950 border border-amber-300 dark:border-amber-700 text-xs font-mono break-all select-all"
                >
                  {newlyCreated.token}
                </code>
                <button
                  type="button"
                  onClick={() => void copyText(newlyCreated.token, 'token')}
                  className="h-9 px-3 rounded-lg bg-amber-600 hover:bg-amber-700 text-white text-xs font-medium flex items-center gap-1.5 shrink-0"
                >
                  {copiedToken ? (
                    <>
                      <Check className="w-3.5 h-3.5" />
                      Copied
                    </>
                  ) : (
                    <>
                      <Copy className="w-3.5 h-3.5" />
                      Copy Password
                    </>
                  )}
                </button>
              </div>
            </div>
          )}

          {/* Active tokens list */}
          <div className="space-y-2">
            <div className="text-xs font-medium text-zinc-600 dark:text-zinc-300">
              Active app passwords ({items.length})
            </div>
            {loading ? (
              <div className="py-6 flex items-center justify-center text-zinc-500 text-sm gap-2">
                <Loader2 className="w-4 h-4 animate-spin" />
                Loading...
              </div>
            ) : items.length === 0 ? (
              <div className="py-6 text-center rounded-xl border border-dashed border-zinc-200 dark:border-zinc-800 text-xs text-zinc-500 dark:text-zinc-400">
                No app passwords created yet.
              </div>
            ) : (
              <div className="divide-y divide-zinc-200 dark:divide-zinc-800 rounded-xl border border-zinc-200 dark:border-zinc-800 overflow-hidden">
                {items.map((item) => (
                  <div
                    key={item.id}
                    className="px-3.5 py-2.5 flex items-center justify-between gap-3 bg-white dark:bg-zinc-900"
                  >
                    <div className="min-w-0 flex items-center gap-2.5">
                      <KeyRound className="w-4 h-4 text-zinc-400 shrink-0" />
                      <div className="min-w-0">
                        <div className="text-sm font-medium truncate">{item.label}</div>
                        <div className="text-[11px] text-zinc-500 dark:text-zinc-400 flex flex-wrap items-center gap-x-2">
                          <code className="font-mono">{item.tokenPrefix}…</code>
                          <span>Created {formatDate(item.createdAt)}</span>
                          <span>
                            Last used: {item.lastUsedAt ? formatDate(item.lastUsedAt) : 'Never'}
                          </span>
                        </div>
                      </div>
                    </div>
                    <button
                      type="button"
                      onClick={() => void handleRevoke(item)}
                      disabled={revokingId === item.id}
                      className="h-8 px-2.5 rounded-lg border border-red-200 dark:border-red-900/60 text-red-600 dark:text-red-400 hover:bg-red-50 dark:hover:bg-red-950/30 disabled:opacity-50 text-xs font-medium flex items-center gap-1 shrink-0"
                    >
                      {revokingId === item.id ? (
                        <Loader2 className="w-3.5 h-3.5 animate-spin" />
                      ) : (
                        <Trash2 className="w-3.5 h-3.5" />
                      )}
                      Revoke
                    </button>
                  </div>
                ))}
              </div>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
