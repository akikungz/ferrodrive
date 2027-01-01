import { useEffect, useState } from 'react';
import {
  Check,
  Clock,
  Copy,
  Link2,
  Loader2,
  Lock,
  Trash2,
  UserPlus,
  Users,
  X,
} from 'lucide-react';
import { api, formatDate } from '../api';
import type { DirectoryUserDto, FileGrantDto, FileItem, ShareItem } from '../types';

interface ShareModalProps {
  targetItem: FileItem;
  allowPublicShares: boolean;
  onClose: () => void;
  onNotify: (type: 'success' | 'error' | 'info', msg: string) => void;
  onChanged?: () => void;
}

const EXPIRY_OPTIONS = [
  { label: 'Never', value: 'never' },
  { label: '1 hour', value: '1h' },
  { label: '1 day', value: '1d' },
  { label: '7 days', value: '7d' },
  { label: '30 days', value: '30d' },
  { label: 'Custom date', value: 'custom' },
];

export function ShareModal({
  targetItem,
  allowPublicShares,
  onClose,
  onNotify,
  onChanged,
}: ShareModalProps) {
  const [tab, setTab] = useState<'users' | 'public'>('users');

  // Public share links state
  const [shares, setShares] = useState<ShareItem[]>([]);
  const [loadingShares, setLoadingShares] = useState(true);
  const [creatingShare, setCreatingShare] = useState(false);
  const [expiryPreset, setExpiryPreset] = useState('7d');
  const [customExpiry, setCustomExpiry] = useState('');
  const [password, setPassword] = useState('');
  const [maxDownloads, setMaxDownloads] = useState('');
  const [shareMode, setShareMode] = useState<'download' | 'upload'>('download');
  const [copiedId, setCopiedId] = useState<string | null>(null);

  // User-to-user grants state
  const [grants, setGrants] = useState<FileGrantDto[]>([]);
  const [loadingGrants, setLoadingGrants] = useState(true);
  const [userQuery, setUserQuery] = useState('');
  const [directoryUsers, setDirectoryUsers] = useState<DirectoryUserDto[]>([]);
  const [selectedUserId, setSelectedUserId] = useState('');
  const [grantPermission, setGrantPermission] = useState<'viewer' | 'editor'>('viewer');
  const [savingGrant, setSavingGrant] = useState(false);

  const loadData = async () => {
    setLoadingShares(true);
    setLoadingGrants(true);
    try {
      const [sRes, gRes] = await Promise.all([
        api.listShares(targetItem?.path),
        api.listGrants(targetItem?.path),
      ]);
      setShares(sRes.shares);
      setGrants(gRes.grants);
    } catch (err: any) {
      onNotify('error', err?.message || 'Failed to load shares');
    } finally {
      setLoadingShares(false);
      setLoadingGrants(false);
    }
  };

  useEffect(() => {
    loadData();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [targetItem?.path]);

  useEffect(() => {
    let cancelled = false;
    const t = setTimeout(() => {
      api
        .searchDirectoryUsers(userQuery)
        .then((res) => {
          if (cancelled) return;
          setDirectoryUsers(res.users);
          setSelectedUserId((prev) => {
            if (res.users.length === 0) return '';
            if (res.users.some((u) => u.id === prev)) return prev;
            return res.users[0].id;
          });
        })
        .catch(() => {});
    }, 150);
    return () => {
      cancelled = true;
      clearTimeout(t);
    };
  }, [targetItem.path, userQuery]);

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

  const handleGrantSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!targetItem || !selectedUserId) return;
    setSavingGrant(true);
    try {
      const created = await api.upsertGrant({
        path: targetItem.path,
        granteeUserId: selectedUserId,
        permission: grantPermission,
      });
      setGrants((prev) => [
        created,
        ...prev.filter(
          (g) =>
            !(
              g.granteeUserId === created.granteeUserId &&
              g.filePath === created.filePath
            )
        ),
      ]);
      onNotify(
        'success',
        `Granted ${created.permission} access to ${created.granteeDisplayName}`
      );
      onChanged?.();
    } catch (err: any) {
      onNotify('error', err?.message || 'Failed to grant access');
    } finally {
      setSavingGrant(false);
    }
  };

  const handleRevokeGrant = async (id: string) => {
    try {
      await api.deleteGrant(id);
      setGrants((prev) => prev.filter((g) => g.id !== id));
      onNotify('success', 'User access revoked');
      onChanged?.();
    } catch (err: any) {
      onNotify('error', err?.message || 'Failed to revoke access');
    }
  };

  const handleCreateShare = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!targetItem) return;
    setCreatingShare(true);
    try {
      const maxDl = maxDownloads.trim() ? parseInt(maxDownloads.trim(), 10) : null;
      const created = await api.createShare({
        path: targetItem.path,
        expiresAt: computeExpiresAt(),
        password: password.trim() || null,
        maxDownloads: maxDl && maxDl > 0 ? maxDl : null,
        mode: targetItem.isDir ? shareMode : 'download',
      });
      setShares((prev) => [created, ...prev]);
      setPassword('');
      setMaxDownloads('');
      const copied = await copyUrl(created.id, created.url);
      if (copied) {
        onNotify('success', 'Share link created and copied to clipboard');
      } else {
        onNotify('info', 'Share link created (copy manually — clipboard unavailable)');
      }
      onChanged?.();
    } catch (err: any) {
      onNotify('error', err?.message || 'Failed to create share link');
    } finally {
      setCreatingShare(false);
    }
  };

  const handleRevokeShare = async (id: string) => {
    try {
      await api.deleteShare(id);
      setShares((prev) => prev.filter((s) => s.id !== id));
      onNotify('success', 'Share link revoked');
      onChanged?.();
    } catch (err: any) {
      onNotify('error', err?.message || 'Failed to revoke share link');
    }
  };

  const copyUrl = async (id: string, url: string): Promise<boolean> => {
    const absoluteUrl = url.startsWith('http') ? url : `${window.location.origin}${url}`;
    try {
      await navigator.clipboard.writeText(absoluteUrl);
      setCopiedId(id);
      setTimeout(() => setCopiedId((cur) => (cur === id ? null : cur)), 2000);
      return true;
    } catch {
      return false;
    }
  };

  return (
    <div
      className="fixed inset-0 z-50 bg-black/50 backdrop-blur-xs flex items-center justify-center p-4"
      onClick={onClose}
    >
      <div
        role="dialog"
        aria-modal="true"
        className="w-full max-w-lg rounded-2xl border border-zinc-200 dark:border-zinc-700 bg-white dark:bg-zinc-900 shadow-2xl overflow-hidden flex flex-col max-h-[88vh]"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="px-5 py-4 border-b border-zinc-200 dark:border-zinc-800 flex items-center justify-between">
          <div className="flex items-center gap-2 min-w-0">
            <Link2 className="w-4 h-4 text-blue-500 shrink-0" />
            <h2 className="font-semibold text-sm truncate">
              {`Share "${targetItem.name}"`}
            </h2>
          </div>
          <button
            onClick={onClose}
            className="p-1 rounded-lg text-zinc-500 hover:bg-zinc-100 dark:hover:bg-zinc-800"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        {/* Tabs */}
        <div className="px-5 border-b border-zinc-200 dark:border-zinc-800 flex items-center gap-1 bg-zinc-50/70 dark:bg-zinc-950/40">
          <button
            onClick={() => setTab('users')}
            className={`px-3 py-2 text-xs font-medium flex items-center gap-1.5 border-b-2 transition-colors ${
              tab === 'users'
                ? 'border-blue-600 text-blue-600 dark:text-blue-400'
                : 'border-transparent text-zinc-500 hover:text-zinc-800 dark:hover:text-zinc-200'
            }`}
          >
            <Users className="w-3.5 h-3.5" />
            Share with Users ({grants.length})
          </button>
          <button
            onClick={() => setTab('public')}
            className={`px-3 py-2 text-xs font-medium flex items-center gap-1.5 border-b-2 transition-colors ${
              tab === 'public'
                ? 'border-blue-600 text-blue-600 dark:text-blue-400'
                : 'border-transparent text-zinc-500 hover:text-zinc-800 dark:hover:text-zinc-200'
            }`}
          >
            <Link2 className="w-3.5 h-3.5" />
            Public Links ({shares.length})
          </button>
        </div>

        <div className="overflow-y-auto p-5 space-y-5">
          {tab === 'users' ? (
            <>
              {targetItem && (
                <form
                  onSubmit={handleGrantSubmit}
                  className="rounded-xl border border-zinc-200 dark:border-zinc-800 bg-zinc-50 dark:bg-zinc-950/50 p-4 space-y-3"
                >
                  <div className="text-xs font-semibold uppercase tracking-wide text-zinc-500 dark:text-zinc-400">
                    Grant Access to Another User
                  </div>
                  <input
                    type="text"
                    value={userQuery}
                    onChange={(e) => setUserQuery(e.target.value)}
                    placeholder="Search user by name or email..."
                    className="w-full h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-900 focus:outline-none focus:border-blue-500"
                  />
                  <div className="grid grid-cols-1 sm:grid-cols-3 gap-2">
                    <select
                      required
                      value={selectedUserId}
                      onChange={(e) => setSelectedUserId(e.target.value)}
                      className="sm:col-span-2 h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-900 focus:outline-none focus:border-blue-500"
                    >
                      {directoryUsers.length === 0 ? (
                        <option value="">No other users found</option>
                      ) : (
                        directoryUsers.map((u) => (
                          <option key={u.id} value={u.id}>
                            {u.displayName} ({u.username})
                          </option>
                        ))
                      )}
                    </select>
                    <select
                      value={grantPermission}
                      onChange={(e) =>
                        setGrantPermission(e.target.value as 'viewer' | 'editor')
                      }
                      className="h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-900 focus:outline-none focus:border-blue-500"
                    >
                      <option value="viewer">Viewer</option>
                      <option value="editor">Editor</option>
                    </select>
                  </div>
                  <button
                    type="submit"
                    disabled={savingGrant || !selectedUserId}
                    className="w-full h-9 rounded-lg bg-blue-600 hover:bg-blue-700 disabled:opacity-50 text-white text-sm font-medium flex items-center justify-center gap-2"
                  >
                    {savingGrant ? (
                      <Loader2 className="w-4 h-4 animate-spin" />
                    ) : (
                      <UserPlus className="w-4 h-4" />
                    )}
                    Grant Access
                  </button>
                </form>
              )}

              <div>
                <div className="text-xs font-semibold uppercase tracking-wide text-zinc-500 dark:text-zinc-400 mb-2">
                  Users with Access ({grants.length})
                </div>
                {loadingGrants ? (
                  <div className="flex items-center justify-center py-8 text-zinc-500 text-sm gap-2">
                    <Loader2 className="w-4 h-4 animate-spin" />
                    Loading...
                  </div>
                ) : grants.length === 0 ? (
                  <div className="text-center py-8 text-sm text-zinc-500 dark:text-zinc-400 border border-dashed border-zinc-200 dark:border-zinc-800 rounded-xl">
                    Only you have access to this item right now.
                  </div>
                ) : (
                  <div className="space-y-2">
                    {grants.map((g) => (
                      <div
                        key={g.id}
                        className="rounded-xl border border-zinc-200 dark:border-zinc-800 p-3 flex items-center justify-between gap-3"
                      >
                        <div className="min-w-0">
                          <div className="text-sm font-medium truncate">
                            {g.granteeDisplayName}{' '}
                            <span className="text-xs font-normal text-zinc-500">
                              ({g.granteeUsername})
                            </span>
                          </div>
                          <div className="text-[11px] text-zinc-500 font-mono truncate">
                            {g.filePath}
                          </div>
                        </div>
                        <div className="flex items-center gap-1.5 shrink-0">
                          <span
                            className={`px-2 py-0.5 rounded text-[11px] font-medium capitalize ${
                              g.permission === 'editor'
                                ? 'bg-emerald-100 text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300'
                                : 'bg-zinc-100 text-zinc-600 dark:bg-zinc-800 dark:text-zinc-300'
                            }`}
                          >
                            {g.permission}
                          </span>
                          <button
                            onClick={() => handleRevokeGrant(g.id)}
                            className="p-1.5 rounded-lg hover:bg-red-50 dark:hover:bg-red-950/40 text-red-500"
                            title="Revoke access"
                          >
                            <Trash2 className="w-4 h-4" />
                          </button>
                        </div>
                      </div>
                    ))}
                  </div>
                )}
              </div>
            </>
          ) : (
            <>
              {targetItem &&
                (allowPublicShares ? (
                  <form
                    onSubmit={handleCreateShare}
                    className="rounded-xl border border-zinc-200 dark:border-zinc-800 bg-zinc-50 dark:bg-zinc-950/50 p-4 space-y-3"
                  >
                    <div className="text-xs font-semibold uppercase tracking-wide text-zinc-500 dark:text-zinc-400">
                      Create Public Link
                    </div>

                    {targetItem.isDir && (
                      <div className="space-y-1">
                        <span className="text-xs text-zinc-600 dark:text-zinc-400">Link Mode</span>
                        <div className="grid grid-cols-2 gap-1.5">
                          <button
                            type="button"
                            onClick={() => setShareMode('download')}
                            className={`h-9 px-2.5 rounded-lg border text-xs font-medium transition-colors ${
                              shareMode === 'download'
                                ? 'border-blue-600 bg-blue-50 text-blue-700 dark:bg-blue-950/50 dark:text-blue-300'
                                : 'border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-900 text-zinc-600 dark:text-zinc-300 hover:bg-zinc-100 dark:hover:bg-zinc-800'
                            }`}
                          >
                            Download / View
                          </button>
                          <button
                            type="button"
                            onClick={() => setShareMode('upload')}
                            className={`h-9 px-2.5 rounded-lg border text-xs font-medium transition-colors ${
                              shareMode === 'upload'
                                ? 'border-blue-600 bg-blue-50 text-blue-700 dark:bg-blue-950/50 dark:text-blue-300'
                                : 'border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-900 text-zinc-600 dark:text-zinc-300 hover:bg-zinc-100 dark:hover:bg-zinc-800'
                            }`}
                          >
                            File Drop (Upload Only)
                          </button>
                        </div>
                        {shareMode === 'upload' && (
                          <p className="text-[11px] text-zinc-500 dark:text-zinc-400">
                            External users can upload files here without viewing or downloading existing contents.
                          </p>
                        )}
                      </div>
                    )}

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
                          {targetItem.isDir && shareMode === 'upload'
                            ? 'Max uploads (optional)'
                            : 'Max downloads (optional)'}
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
                      disabled={creatingShare}
                      className="w-full h-9 rounded-lg bg-blue-600 hover:bg-blue-700 disabled:opacity-60 text-white text-sm font-medium flex items-center justify-center gap-2 transition-colors"
                    >
                      {creatingShare && <Loader2 className="w-4 h-4 animate-spin" />}
                      Create &amp; Copy Link
                    </button>
                  </form>
                ) : (
                  <div className="p-3 rounded-xl bg-amber-50 dark:bg-amber-950/30 border border-amber-200 dark:border-amber-900 text-xs text-amber-800 dark:text-amber-300">
                    Public share links are currently disabled by the administrator. Use &ldquo;Share with Users&rdquo; instead.
                  </div>
                ))}

              <div>
                <div className="text-xs font-semibold uppercase tracking-wide text-zinc-500 dark:text-zinc-400 mb-2">
                  Active Share Links ({shares.length})
                </div>

                {loadingShares ? (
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
                            {s.mode === 'upload' && (
                              <span className="px-1.5 py-0.5 rounded text-[10px] font-medium bg-indigo-100 text-indigo-700 dark:bg-indigo-950/60 dark:text-indigo-300 shrink-0">
                                File Drop
                              </span>
                            )}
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
                              {s.mode === 'upload' ? 'Uploads' : 'Downloads'}: {s.downloadCount}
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
                            onClick={() => handleRevokeShare(s.id)}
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
            </>
          )}
        </div>
      </div>
    </div>
  );
}
