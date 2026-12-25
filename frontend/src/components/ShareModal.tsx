import { useEffect, useState } from 'react';
import {
  Check,
  Clock,
  Copy,
  Link2,
  Loader2,
  Lock,
  Trash2,
  X,
} from 'lucide-react';
import { api, formatDate } from '../api';
import type { FileItem, ShareItem } from '../types';

interface ShareModalProps {
  /** If provided, show create form for this item + shares for it. Otherwise manage all shares. */
  targetItem: FileItem | null;
  onClose: () => void;
  onNotify: (type: 'success' | 'error', msg: string) => void;
}

const EXPIRY_OPTIONS = [
  { label: 'Never', value: 'never' },
  { label: '1 hour', value: '1h' },
  { label: '1 day', value: '1d' },
  { label: '7 days', value: '7d' },
  { label: '30 days', value: '30d' },
  { label: 'Custom date', value: 'custom' },
];

export function ShareModal({ targetItem, onClose, onNotify }: ShareModalProps) {
  const [shares, setShares] = useState<ShareItem[]>([]);
  const [loading, setLoading] = useState(true);
  const [creating, setCreating] = useState(false);

  const [expiryPreset, setExpiryPreset] = useState('7d');
  const [customExpiry, setCustomExpiry] = useState('');
  const [password, setPassword] = useState('');
  const [maxDownloads, setMaxDownloads] = useState('');
  const [copiedId, setCopiedId] = useState<string | null>(null);

  const loadShares = async () => {
    setLoading(true);
    try {
      const res = await api.listShares(targetItem?.path);
      setShares(res.shares);
    } catch (err: any) {
      onNotify('error', err?.message || 'Failed to load shares');
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    loadShares();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [targetItem?.path]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [onClose]);

  const computeExpiresAt = (): string | null => {
    const now = Date.now();
    switch (expiryPreset) {
      case '1h':
        return new Date(now + 3600 * 1000).toISOString();
      case '1d':
        return new Date(now + 86400 * 1000).toISOString();
      case '7d':
        return new Date(now + 7 * 86400 * 1000).toISOString();
      case '30d':
        return new Date(now + 30 * 86400 * 1000).toISOString();
      case 'custom':
        return customExpiry ? new Date(customExpiry).toISOString() : null;
      default:
        return null;
    }
  };

  const handleCreate = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!targetItem) return;
    setCreating(true);
    try {
      const maxDl = maxDownloads.trim() ? parseInt(maxDownloads.trim(), 10) : null;
      const created = await api.createShare({
        path: targetItem.path,
        expiresAt: computeExpiresAt(),
        password: password.trim() || null,
        maxDownloads: maxDl && maxDl > 0 ? maxDl : null,
      });
      setShares((prev) => [created, ...prev]);
      setPassword('');
      setMaxDownloads('');
      await copyUrl(created.id, created.url);
      onNotify('success', 'Share link created and copied to clipboard');
    } catch (err: any) {
      onNotify('error', err?.message || 'Failed to create share link');
    } finally {
      setCreating(false);
    }
  };

  const handleRevoke = async (id: string) => {
    try {
      await api.deleteShare(id);
      setShares((prev) => prev.filter((s) => s.id !== id));
      onNotify('success', 'Share link revoked');
    } catch (err: any) {
      onNotify('error', err?.message || 'Failed to revoke share link');
    }
  };

  const copyUrl = async (id: string, url: string) => {
    const absoluteUrl = url.startsWith('http') ? url : `${window.location.origin}${url}`;
    try {
      await navigator.clipboard.writeText(absoluteUrl);
      setCopiedId(id);
      setTimeout(() => setCopiedId((cur) => (cur === id ? null : cur)), 2000);
    } catch {
      // fallback ignored
    }
  };

  return (
    <div
      className="fixed inset-0 z-50 bg-black/50 backdrop-blur-xs flex items-center justify-center p-4"
      onClick={onClose}
    >
      <div
        className="w-full max-w-lg rounded-2xl border border-zinc-200 dark:border-zinc-700 bg-white dark:bg-zinc-900 shadow-2xl overflow-hidden flex flex-col max-h-[88vh]"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="px-5 py-4 border-b border-zinc-200 dark:border-zinc-800 flex items-center justify-between">
          <div className="flex items-center gap-2 min-w-0">
            <Link2 className="w-4 h-4 text-blue-500 shrink-0" />
            <h2 className="font-semibold text-sm truncate">
              {targetItem ? `Share "${targetItem.name}"` : 'Manage Share Links'}
            </h2>
          </div>
          <button
            onClick={onClose}
            className="p-1 rounded-lg text-zinc-500 hover:bg-zinc-100 dark:hover:bg-zinc-800"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="overflow-y-auto p-5 space-y-5">
          {targetItem && (
            <form
              onSubmit={handleCreate}
              className="rounded-xl border border-zinc-200 dark:border-zinc-800 bg-zinc-50 dark:bg-zinc-950/50 p-4 space-y-3"
            >
              <div className="text-xs font-semibold uppercase tracking-wide text-zinc-500 dark:text-zinc-400">
                Create Public Link
              </div>

              <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                <label className="block">
                  <span className="text-xs text-zinc-600 dark:text-zinc-400">Expiration</span>
                  <select
                    value={expiryPreset}
                    onChange={(e) => setExpiryPreset(e.target.value)}
                    className="mt-1 w-full h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-900 focus:outline-none focus:border-blue-500"
                  >
                    {EXPIRY_OPTIONS.map((opt) => (
                      <option key={opt.value} value={opt.value}>
                        {opt.label}
                      </option>
                    ))}
                  </select>
                </label>

                <label className="block">
                  <span className="text-xs text-zinc-600 dark:text-zinc-400">
                    Max downloads (optional)
                  </span>
                  <input
                    type="number"
                    min="1"
                    value={maxDownloads}
                    onChange={(e) => setMaxDownloads(e.target.value)}
                    placeholder="Unlimited"
                    className="mt-1 w-full h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-900 focus:outline-none focus:border-blue-500"
                  />
                </label>
              </div>

              {expiryPreset === 'custom' && (
                <label className="block">
                  <span className="text-xs text-zinc-600 dark:text-zinc-400">
                    Custom expiration date &amp; time
                  </span>
                  <input
                    type="datetime-local"
                    required
                    value={customExpiry}
                    onChange={(e) => setCustomExpiry(e.target.value)}
                    className="mt-1 w-full h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-900 focus:outline-none focus:border-blue-500"
                  />
                </label>
              )}

              <label className="block">
                <span className="text-xs text-zinc-600 dark:text-zinc-400">
                  Password protection (optional)
                </span>
                <input
                  type="password"
                  value={password}
                  onChange={(e) => setPassword(e.target.value)}
                  placeholder="Leave empty for no password"
                  className="mt-1 w-full h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-900 focus:outline-none focus:border-blue-500"
                />
              </label>

              <button
                type="submit"
                disabled={creating}
                className="w-full h-9 rounded-lg bg-blue-600 hover:bg-blue-700 disabled:opacity-60 text-white text-sm font-medium flex items-center justify-center gap-2 transition-colors"
              >
                {creating && <Loader2 className="w-4 h-4 animate-spin" />}
                Create &amp; Copy Link
              </button>
            </form>
          )}

          <div>
            <div className="text-xs font-semibold uppercase tracking-wide text-zinc-500 dark:text-zinc-400 mb-2">
              Active Share Links ({shares.length})
            </div>

            {loading ? (
              <div className="flex items-center justify-center py-8 text-zinc-500 text-sm gap-2">
                <Loader2 className="w-4 h-4 animate-spin" />
                Loading...
              </div>
            ) : shares.length === 0 ? (
              <div className="text-center py-8 text-sm text-zinc-500 dark:text-zinc-400 border border-dashed border-zinc-200 dark:border-zinc-800 rounded-xl">
                No active share links yet.
              </div>
            ) : (
              <div className="space-y-2">
                {shares.map((s) => (
                  <div
                    key={s.id}
                    className="rounded-xl border border-zinc-200 dark:border-zinc-800 p-3 flex items-start justify-between gap-3"
                  >
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center gap-1.5">
                        <span className="text-sm font-medium truncate">{s.name}</span>
                        {s.hasPassword && (
                          <span title="Password protected">
                            <Lock className="w-3.5 h-3.5 text-amber-500 shrink-0" />
                          </span>
                        )}
                      </div>
                      <div className="text-[11px] text-zinc-500 dark:text-zinc-400 truncate mt-0.5 font-mono">
                        {s.filePath}
                      </div>
                      <div className="flex items-center gap-3 mt-1.5 text-[11px] text-zinc-500 dark:text-zinc-400 flex-wrap">
                        <span className="inline-flex items-center gap-1">
                          <Clock className="w-3 h-3" />
                          {s.expiresAt ? `Expires ${formatDate(s.expiresAt)}` : 'No expiry'}
                        </span>
                        <span>
                          Downloads: {s.downloadCount}
                          {s.maxDownloads ? ` / ${s.maxDownloads}` : ''}
                        </span>
                      </div>
                    </div>

                    <div className="flex items-center gap-1 shrink-0">
                      <button
                        onClick={() => copyUrl(s.id, s.url)}
                        className="p-2 rounded-lg hover:bg-zinc-100 dark:hover:bg-zinc-800 text-zinc-600 dark:text-zinc-300"
                        title="Copy link"
                      >
                        {copiedId === s.id ? (
                          <Check className="w-4 h-4 text-emerald-500" />
                        ) : (
                          <Copy className="w-4 h-4" />
                        )}
                      </button>
                      <button
                        onClick={() => handleRevoke(s.id)}
                        className="p-2 rounded-lg hover:bg-red-50 dark:hover:bg-red-950/40 text-red-500"
                        title="Revoke link"
                      >
                        <Trash2 className="w-4 h-4" />
                      </button>
                    </div>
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
