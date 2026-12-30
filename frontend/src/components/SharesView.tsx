import { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Check,
  Clock,
  Copy,
  File as FileIconOutline,
  Folder,
  Link2,
  Loader2,
  Lock,
  RefreshCw,
  Search,
  Trash2,
  Upload,
  Users,
  X,
} from 'lucide-react';
import { api, formatDate, parentPath } from '../api';
import type { FileGrantDto, ShareItem } from '../types';
import type { SharesTab } from '../utils/routes';

interface SharesViewProps {
  allowPublicShares: boolean;
  activeTab?: SharesTab;
  onTabChange?: (tab: SharesTab) => void;
  onNavigate: (path: string) => void;
  onNotify: (type: 'success' | 'error' | 'info', msg: string) => void;
}

type ModeFilter = 'all' | 'download' | 'upload';

export function SharesView({
  allowPublicShares,
  activeTab,
  onTabChange,
  onNavigate,
  onNotify,
}: SharesViewProps) {
  const [internalTab, setInternalTab] = useState<SharesTab>(activeTab ?? 'public');
  const tab: SharesTab = activeTab ?? internalTab;

  const setTab = (next: SharesTab) => {
    setInternalTab(next);
    onTabChange?.(next);
  };
  const [modeFilter, setModeFilter] = useState<ModeFilter>('all');
  const [query, setQuery] = useState('');
  const [shares, setShares] = useState<ShareItem[]>([]);
  const [grants, setGrants] = useState<FileGrantDto[]>([]);
  const [loading, setLoading] = useState(true);
  const [refreshing, setRefreshing] = useState(false);
  const [copiedId, setCopiedId] = useState<string | null>(null);
  const [updatingGrantId, setUpdatingGrantId] = useState<string | null>(null);

  const loadData = useCallback(
    async (isRefresh = false) => {
      if (isRefresh) setRefreshing(true);
      else setLoading(true);
      try {
        const [sRes, gRes] = await Promise.all([api.listShares(), api.listGrants()]);
        setShares(sRes.shares);
        setGrants(gRes.grants);
      } catch (err: unknown) {
        onNotify('error', err instanceof Error ? err.message : 'Failed to load shares');
      } finally {
        setLoading(false);
        setRefreshing(false);
      }
    },
    [onNotify]
  );

  useEffect(() => {
    void loadData(false);
  }, [loadData]);

  const qLower = query.trim().toLowerCase();

  const filteredShares = useMemo(() => {
    return shares.filter((s) => {
      if (modeFilter === 'upload' && s.mode !== 'upload') return false;
      if (modeFilter === 'download' && s.mode === 'upload') return false;
      if (!qLower) return true;
      return (
        s.name.toLowerCase().includes(qLower) || s.filePath.toLowerCase().includes(qLower)
      );
    });
  }, [shares, modeFilter, qLower]);

  const filteredGrants = useMemo(() => {
    return grants.filter((g) => {
      if (!qLower) return true;
      return (
        g.name.toLowerCase().includes(qLower) ||
        g.filePath.toLowerCase().includes(qLower) ||
        g.granteeDisplayName.toLowerCase().includes(qLower) ||
        g.granteeUsername.toLowerCase().includes(qLower) ||
        (g.granteeEmail || '').toLowerCase().includes(qLower)
      );
    });
  }, [grants, qLower]);

  const copyShareUrl = async (id: string, url: string) => {
    const abs = url.startsWith('http') ? url : `${window.location.origin}${url}`;
    try {
      await navigator.clipboard.writeText(abs);
      setCopiedId(id);
      setTimeout(() => setCopiedId((cur) => (cur === id ? null : cur)), 2000);
      onNotify('success', 'Share link copied to clipboard');
    } catch {
      onNotify('error', 'Clipboard copy failed');
    }
  };

  const handleRevokeShare = async (s: ShareItem) => {
    try {
      await api.deleteShare(s.id);
      setShares((prev) => prev.filter((item) => item.id !== s.id));
      onNotify('success', `Revoked share link for "${s.name}"`);
    } catch (err: unknown) {
      onNotify('error', err instanceof Error ? err.message : 'Failed to revoke share link');
    }
  };

  const handleUpdateGrantPermission = async (
    g: FileGrantDto,
    nextPerm: 'viewer' | 'editor'
  ) => {
    if (nextPerm === g.permission) return;
    setUpdatingGrantId(g.id);
    try {
      const updated = await api.upsertGrant({
        path: g.filePath,
        granteeUserId: g.granteeUserId,
        permission: nextPerm,
      });
      setGrants((prev) => prev.map((x) => (x.id === g.id ? updated : x)));
      onNotify('success', `Updated ${g.granteeDisplayName} to ${nextPerm}`);
    } catch (err: unknown) {
      onNotify('error', err instanceof Error ? err.message : 'Failed to update access');
    } finally {
      setUpdatingGrantId(null);
    }
  };

  const handleRevokeGrant = async (g: FileGrantDto) => {
    try {
      await api.deleteGrant(g.id);
      setGrants((prev) => prev.filter((item) => item.id !== g.id));
      onNotify('success', `Revoked access for ${g.granteeDisplayName}`);
    } catch (err: unknown) {
      onNotify('error', err instanceof Error ? err.message : 'Failed to revoke access');
    }
  };

  const navigateToItemLocation = (filePath: string, isDir: boolean) => {
    onNavigate(isDir ? filePath : parentPath(filePath));
  };

  return (
    <div className="flex-1 shrink-0 bg-zinc-50/40 dark:bg-zinc-950/30">
      <div className="max-w-6xl mx-auto p-4 sm:p-6 pb-20 space-y-5">
        {/* Header */}
        <div className="flex items-start sm:items-center justify-between gap-3 flex-wrap">
          <div>
            <h1 className="text-lg font-semibold text-zinc-900 dark:text-zinc-100 flex items-center gap-2">
              <Link2 className="w-5 h-5 text-blue-600 dark:text-blue-400" />
              Share Links &amp; Access
            </h1>
            <p className="text-xs text-zinc-500 dark:text-zinc-400 mt-0.5">
              Manage your active public links, File Drop folders, and user-to-user access grants.
            </p>
          </div>
          <div className="flex items-center gap-2 w-full sm:w-auto">
            <div className="relative flex-1 sm:w-64">
              <Search className="w-3.5 h-3.5 text-zinc-400 absolute left-3 top-1/2 -translate-y-1/2 pointer-events-none" />
              <input
                type="text"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder="Filter by name, path, or user..."
                className="w-full h-9 pl-8 pr-8 text-xs rounded-lg border border-zinc-200 dark:border-zinc-700 bg-white dark:bg-zinc-900 focus:outline-none focus:border-blue-500"
              />
              {query && (
                <button
                  onClick={() => setQuery('')}
                  className="absolute right-2 top-1/2 -translate-y-1/2 text-zinc-400 hover:text-zinc-600"
                  aria-label="Clear filter"
                >
                  <X className="w-3.5 h-3.5" />
                </button>
              )}
            </div>
            <button
              onClick={() => void loadData(true)}
              disabled={loading || refreshing}
              className="h-9 px-3 rounded-lg border border-zinc-200 dark:border-zinc-700 bg-white dark:bg-zinc-900 hover:bg-zinc-100 dark:hover:bg-zinc-800 text-xs font-medium inline-flex items-center gap-1.5 disabled:opacity-60 shrink-0"
            >
              <RefreshCw className={`w-3.5 h-3.5 ${refreshing ? 'animate-spin' : ''}`} />
              Refresh
            </button>
          </div>
        </div>

        {/* Tabbed card container */}
        <div className="rounded-2xl border border-zinc-200 dark:border-zinc-800 bg-white dark:bg-zinc-900 overflow-hidden shadow-xs">
          <div className="px-4 sm:px-5 border-b border-zinc-200 dark:border-zinc-800 flex items-center justify-between gap-3 flex-wrap bg-zinc-50/70 dark:bg-zinc-950/40">
            <div className="flex items-center gap-1">
              <button
                onClick={() => setTab('public')}
                className={`px-3 py-3 text-xs sm:text-sm font-medium flex items-center gap-1.5 border-b-2 transition-colors ${
                  tab === 'public'
                    ? 'border-blue-600 text-blue-600 dark:text-blue-400'
                    : 'border-transparent text-zinc-500 hover:text-zinc-800 dark:hover:text-zinc-200'
                }`}
              >
                <Link2 className="w-4 h-4" />
                <span>Public Links</span>
                <span
                  className={`ml-0.5 px-1.5 py-0.5 rounded-full text-[10px] font-semibold tabular-nums ${
                    tab === 'public'
                      ? 'bg-blue-100 dark:bg-blue-950 text-blue-700 dark:text-blue-300'
                      : 'bg-zinc-200/80 dark:bg-zinc-800 text-zinc-600 dark:text-zinc-400'
                  }`}
                >
                  {shares.length}
                </span>
              </button>
              <button
                onClick={() => setTab('users')}
                className={`px-3 py-3 text-xs sm:text-sm font-medium flex items-center gap-1.5 border-b-2 transition-colors ${
                  tab === 'users'
                    ? 'border-blue-600 text-blue-600 dark:text-blue-400'
                    : 'border-transparent text-zinc-500 hover:text-zinc-800 dark:hover:text-zinc-200'
                }`}
              >
                <Users className="w-4 h-4" />
                <span>Shared with Users</span>
                <span
                  className={`ml-0.5 px-1.5 py-0.5 rounded-full text-[10px] font-semibold tabular-nums ${
                    tab === 'users'
                      ? 'bg-blue-100 dark:bg-blue-950 text-blue-700 dark:text-blue-300'
                      : 'bg-zinc-200/80 dark:bg-zinc-800 text-zinc-600 dark:text-zinc-400'
                  }`}
                >
                  {grants.length}
                </span>
              </button>
            </div>

            {tab === 'public' && (
              <div className="flex items-center gap-1 py-2">
                {(
                  [
                    { id: 'all', label: 'All' },
                    { id: 'download', label: 'Download' },
                    { id: 'upload', label: 'File Drop' },
                  ] as const
                ).map(({ id, label }) => (
                  <button
                    key={id}
                    onClick={() => setModeFilter(id)}
                    className={`h-7 px-2.5 rounded-md text-[11px] font-medium transition-colors ${
                      modeFilter === id
                        ? 'bg-blue-600 text-white'
                        : 'text-zinc-600 dark:text-zinc-400 hover:bg-zinc-200/70 dark:hover:bg-zinc-800'
                    }`}
                  >
                    {label}
                  </button>
                ))}
              </div>
            )}
          </div>

          <div className="p-4 sm:p-5">
            {!allowPublicShares && tab === 'public' && (
              <div className="mb-4 p-3 rounded-xl bg-amber-50 dark:bg-amber-950/30 border border-amber-200 dark:border-amber-900 text-xs text-amber-800 dark:text-amber-300">
                Public share links are currently disabled by the administrator. Existing links cannot be created until re-enabled.
              </div>
            )}

            {loading ? (
              <div className="flex items-center justify-center py-20 text-zinc-500 gap-2 text-sm">
                <Loader2 className="w-5 h-5 animate-spin" />
                Loading shares...
              </div>
            ) : tab === 'public' ? (
              filteredShares.length === 0 ? (
                <div className="py-16 text-center rounded-xl border border-dashed border-zinc-200 dark:border-zinc-800 space-y-2">
                  <Link2 className="w-8 h-8 mx-auto text-zinc-300 dark:text-zinc-700" />
                  <p className="text-sm font-medium text-zinc-700 dark:text-zinc-300">
                    {query || modeFilter !== 'all'
                      ? 'No matching share links'
                      : 'No active public share links'}
                  </p>
                  <p className="text-xs text-zinc-500 dark:text-zinc-400">
                    Select any file or folder in My Home and click Share to create a link.
                  </p>
                </div>
              ) : (
                <div className="overflow-x-auto">
                  <table className="w-full border-collapse text-sm">
                    <thead>
                      <tr className="border-b border-zinc-200 dark:border-zinc-800 text-left text-xs font-medium text-zinc-500 dark:text-zinc-400">
                        <th className="pb-2.5 pr-3">Item</th>
                        <th className="pb-2.5 px-3">Mode</th>
                        <th className="pb-2.5 px-3">Expires</th>
                        <th className="pb-2.5 px-3">Activity</th>
                        <th className="pb-2.5 pl-3 text-right">Actions</th>
                      </tr>
                    </thead>
                    <tbody className="divide-y divide-zinc-100 dark:divide-zinc-800/80">
                      {filteredShares.map((s) => (
                        <tr
                          key={s.id}
                          className="hover:bg-zinc-50/80 dark:hover:bg-zinc-800/40 transition-colors"
                        >
                          <td className="py-3 pr-3">
                            <div className="flex items-center gap-2.5 min-w-0">
                              {s.isDir ? (
                                <Folder className="w-4 h-4 text-blue-500 shrink-0" />
                              ) : (
                                <FileIconOutline className="w-4 h-4 text-zinc-400 shrink-0" />
                              )}
                              <div className="min-w-0">
                                <div className="flex items-center gap-1.5">
                                  <span className="font-medium text-zinc-900 dark:text-zinc-100 truncate">
                                    {s.name}
                                  </span>
                                  {s.hasPassword && (
                                    <span title="Password protected">
                                      <Lock className="w-3.5 h-3.5 text-amber-500 shrink-0" />
                                    </span>
                                  )}
                                </div>
                                <button
                                  type="button"
                                  onClick={() => navigateToItemLocation(s.filePath, s.isDir)}
                                  className="text-[11px] font-mono text-zinc-500 dark:text-zinc-400 hover:text-blue-600 dark:hover:text-blue-400 hover:underline truncate max-w-xs block"
                                >
                                  {s.filePath}
                                </button>
                              </div>
                            </div>
                          </td>
                          <td className="py-3 px-3 whitespace-nowrap">
                            {s.mode === 'upload' ? (
                              <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-[11px] font-medium bg-indigo-100 text-indigo-700 dark:bg-indigo-950/60 dark:text-indigo-300">
                                <Upload className="w-3 h-3" />
                                File Drop
                              </span>
                            ) : (
                              <span className="inline-flex items-center px-2 py-0.5 rounded-full text-[11px] font-medium bg-zinc-100 text-zinc-700 dark:bg-zinc-800 dark:text-zinc-300">
                                Download
                              </span>
                            )}
                          </td>
                          <td className="py-3 px-3 text-xs text-zinc-600 dark:text-zinc-400 whitespace-nowrap">
                            <span className="inline-flex items-center gap-1">
                              <Clock className="w-3.5 h-3.5 text-zinc-400" />
                              {s.expiresAt ? formatDate(s.expiresAt) : 'Never'}
                            </span>
                          </td>
                          <td className="py-3 px-3 text-xs text-zinc-600 dark:text-zinc-400 whitespace-nowrap tabular-nums">
                            {s.mode === 'upload' ? 'Uploads' : 'Downloads'}: {s.downloadCount}
                            {s.maxDownloads ? ` / ${s.maxDownloads}` : ''}
                          </td>
                          <td className="py-3 pl-3 text-right whitespace-nowrap">
                            <div className="inline-flex items-center gap-1">
                              <button
                                onClick={() => void copyShareUrl(s.id, s.url)}
                                className="h-8 px-2.5 rounded-lg border border-zinc-200 dark:border-zinc-700 hover:bg-zinc-100 dark:hover:bg-zinc-800 text-xs font-medium inline-flex items-center gap-1"
                                title="Copy link"
                              >
                                {copiedId === s.id ? (
                                  <>
                                    <Check className="w-3.5 h-3.5 text-emerald-500" />
                                    <span>Copied</span>
                                  </>
                                ) : (
                                  <>
                                    <Copy className="w-3.5 h-3.5" />
                                    <span>Copy</span>
                                  </>
                                )}
                              </button>
                              <button
                                onClick={() => void handleRevokeShare(s)}
                                className="h-8 px-2.5 rounded-lg border border-red-200 dark:border-red-900/60 text-red-600 dark:text-red-400 hover:bg-red-50 dark:hover:bg-red-950/30 text-xs font-medium inline-flex items-center gap-1"
                                title="Revoke link"
                              >
                                <Trash2 className="w-3.5 h-3.5" />
                                <span>Revoke</span>
                              </button>
                            </div>
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              )
            ) : filteredGrants.length === 0 ? (
              <div className="py-16 text-center rounded-xl border border-dashed border-zinc-200 dark:border-zinc-800 space-y-2">
                <Users className="w-8 h-8 mx-auto text-zinc-300 dark:text-zinc-700" />
                <p className="text-sm font-medium text-zinc-700 dark:text-zinc-300">
                  {query ? 'No matching shared grants' : 'Not sharing anything with other users'}
                </p>
                <p className="text-xs text-zinc-500 dark:text-zinc-400">
                  Select a file or folder in My Home and click Share to grant Viewer or Editor access.
                </p>
              </div>
            ) : (
              <div className="overflow-x-auto">
                <table className="w-full border-collapse text-sm">
                  <thead>
                    <tr className="border-b border-zinc-200 dark:border-zinc-800 text-left text-xs font-medium text-zinc-500 dark:text-zinc-400">
                      <th className="pb-2.5 pr-3">Item</th>
                      <th className="pb-2.5 px-3">User</th>
                      <th className="pb-2.5 px-3">Permission</th>
                      <th className="pb-2.5 px-3">Granted</th>
                      <th className="pb-2.5 pl-3 text-right">Actions</th>
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-zinc-100 dark:divide-zinc-800/80">
                    {filteredGrants.map((g) => (
                      <tr
                        key={g.id}
                        className="hover:bg-zinc-50/80 dark:hover:bg-zinc-800/40 transition-colors"
                      >
                        <td className="py-3 pr-3">
                          <div className="flex items-center gap-2.5 min-w-0">
                            {g.isDir ? (
                              <Folder className="w-4 h-4 text-blue-500 shrink-0" />
                            ) : (
                              <FileIconOutline className="w-4 h-4 text-zinc-400 shrink-0" />
                            )}
                            <div className="min-w-0">
                              <div className="font-medium text-zinc-900 dark:text-zinc-100 truncate">
                                {g.name}
                              </div>
                              <button
                                type="button"
                                onClick={() => navigateToItemLocation(g.filePath, g.isDir)}
                                className="text-[11px] font-mono text-zinc-500 dark:text-zinc-400 hover:text-blue-600 dark:hover:text-blue-400 hover:underline truncate max-w-xs block"
                              >
                                {g.filePath}
                              </button>
                            </div>
                          </div>
                        </td>
                        <td className="py-3 px-3">
                          <div className="text-sm font-medium text-zinc-900 dark:text-zinc-100">
                            {g.granteeDisplayName}
                          </div>
                          <div className="text-[11px] text-zinc-500 dark:text-zinc-400">
                            {g.granteeUsername}
                            {g.granteeEmail ? ` · ${g.granteeEmail}` : ''}
                          </div>
                        </td>
                        <td className="py-3 px-3">
                          <select
                            aria-label={`Permission for ${g.granteeDisplayName} on ${g.name}`}
                            value={g.permission}
                            disabled={updatingGrantId === g.id}
                            onChange={(e) =>
                              void handleUpdateGrantPermission(
                                g,
                                e.target.value as 'viewer' | 'editor'
                              )
                            }
                            className="h-8 px-2 text-xs rounded-lg border border-zinc-200 dark:border-zinc-700 bg-white dark:bg-zinc-900 focus:outline-none focus:border-blue-500 disabled:opacity-60"
                          >
                            <option value="viewer">Viewer</option>
                            <option value="editor">Editor</option>
                          </select>
                        </td>
                        <td className="py-3 px-3 text-xs text-zinc-500 dark:text-zinc-400 whitespace-nowrap">
                          {formatDate(g.createdAt)}
                        </td>
                        <td className="py-3 pl-3 text-right whitespace-nowrap">
                          <button
                            onClick={() => void handleRevokeGrant(g)}
                            className="h-8 px-2.5 rounded-lg border border-red-200 dark:border-red-900/60 text-red-600 dark:text-red-400 hover:bg-red-50 dark:hover:bg-red-950/30 text-xs font-medium inline-flex items-center gap-1"
                            title="Revoke access"
                          >
                            <Trash2 className="w-3.5 h-3.5" />
                            <span>Revoke</span>
                          </button>
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
