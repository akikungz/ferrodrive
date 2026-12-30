import { useEffect, useState } from 'react';
import {
  Activity,
  Loader2,
  RefreshCw,
  ScrollText,
  Settings,
  ShieldCheck,
  Users,
} from 'lucide-react';
import { api } from '../api';
import type {
  ActiveSessionDto,
  AdminUserDto,
  AuditLogEntryDto,
  IdentityProviderDto,
  RuntimeSettingsDto,
} from '../types';
import { AdminAuditTab } from './admin/AdminAuditTab';
import { AdminIdpTab } from './admin/AdminIdpTab';
import { DEFAULT_LDAP, DEFAULT_OIDC, type EditingIdpState } from './admin/idpDefaults';
import { AdminSessionsTab } from './admin/AdminSessionsTab';
import { AdminSystemTab } from './admin/AdminSystemTab';
import { AdminUsersTab } from './admin/AdminUsersTab';
import type { AdminTab } from '../utils/routes';

interface AdminViewProps {
  currentUserId: string;
  activeTab?: AdminTab;
  onTabChange?: (tab: AdminTab) => void;
  onNotify: (type: 'success' | 'error', msg: string) => void;
  onSettingsChanged: (settings: RuntimeSettingsDto) => void;
}

export function AdminView({
  currentUserId,
  activeTab,
  onTabChange,
  onNotify,
  onSettingsChanged,
}: AdminViewProps) {
  const [internalTab, setInternalTab] = useState<AdminTab>(activeTab ?? 'idp');
  const tab: AdminTab = activeTab ?? internalTab;

  const setTab = (next: AdminTab) => {
    setInternalTab(next);
    onTabChange?.(next);
  };
  const [loading, setLoading] = useState(true);
  const [refreshing, setRefreshing] = useState(false);

  const [settings, setSettings] = useState<RuntimeSettingsDto>({
    appName: 'Ferrodrive',
    appBaseUrl: '',
    localAuthEnabled: true,
    allowPublicShares: true,
    trashRetentionDays: 30,
    defaultQuotaBytes: null,
    webdavDeleteToTrash: true,
  });
  const [defaultQuotaValue, setDefaultQuotaValue] = useState('');
  const [defaultQuotaUnit, setDefaultQuotaUnit] = useState<'MB' | 'GB'>('GB');
  const [savingSettings, setSavingSettings] = useState(false);

  const [idps, setIdps] = useState<IdentityProviderDto[]>([]);
  const [editingIdp, setEditingIdp] = useState<EditingIdpState | null>(null);
  const [savingIdp, setSavingIdp] = useState(false);
  const [testingIdp, setTestingIdp] = useState(false);
  const [testResult, setTestResult] = useState<{ ok: boolean; msg: string } | null>(null);

  const [users, setUsers] = useState<AdminUserDto[]>([]);
  const [creatingUser, setCreatingUser] = useState(false);

  const [sessions, setSessions] = useState<ActiveSessionDto[]>([]);
  const [sessionsLoaded, setSessionsLoaded] = useState(false);
  const [loadingSessions, setLoadingSessions] = useState(false);

  const [auditLogs, setAuditLogs] = useState<AuditLogEntryDto[]>([]);
  const [loadingAudit, setLoadingAudit] = useState(false);
  const [auditAction, setAuditAction] = useState('all');
  const [auditQuery, setAuditQuery] = useState('');

  const loadSessions = async () => {
    setLoadingSessions(true);
    try {
      const res = await api.listAdminSessions();
      setSessions(res.sessions);
      setSessionsLoaded(true);
    } catch (err: unknown) {
      onNotify('error', err instanceof Error ? err.message : 'Failed to load sessions');
    } finally {
      setLoadingSessions(false);
    }
  };

  const loadAuditLogs = async (action = auditAction, q = auditQuery) => {
    setLoadingAudit(true);
    try {
      const res = await api.listAdminAuditLogs({ limit: 150, action, q });
      setAuditLogs(res.logs);
    } catch (err: unknown) {
      onNotify('error', err instanceof Error ? err.message : 'Failed to load audit logs');
    } finally {
      setLoadingAudit(false);
    }
  };

  const handleRevokeSession = async (id: string) => {
    try {
      await api.revokeAdminSession(id);
      setSessions((prev) => prev.filter((s) => s.id !== id));
      onNotify('success', 'Session revoked');
    } catch (err: unknown) {
      onNotify('error', err instanceof Error ? err.message : 'Failed to revoke session');
    }
  };

  const loadAll = async (isRefresh = false) => {
    if (isRefresh) setRefreshing(true);
    else setLoading(true);
    try {
      const [sRes, iRes, uRes] = await Promise.all([
        api.getAdminSettings(),
        api.listAdminIdps(),
        api.listAdminUsers(),
      ]);
      setSettings(sRes);
      if (sRes.defaultQuotaBytes && sRes.defaultQuotaBytes > 0) {
        const gb = 1024 * 1024 * 1024;
        if (sRes.defaultQuotaBytes % gb === 0) {
          setDefaultQuotaUnit('GB');
          setDefaultQuotaValue(String(sRes.defaultQuotaBytes / gb));
        } else {
          setDefaultQuotaUnit('MB');
          setDefaultQuotaValue(
            String(Math.max(1, Math.round(sRes.defaultQuotaBytes / (1024 * 1024))))
          );
        }
      } else {
        setDefaultQuotaValue('');
      }
      setIdps(iRes.providers);
      setUsers(uRes.users);
      if (isRefresh && tab === 'sessions') await loadSessions();
      if (isRefresh && tab === 'audit') await loadAuditLogs();
    } catch (err: unknown) {
      onNotify('error', err instanceof Error ? err.message : 'Failed to load admin settings');
    } finally {
      setLoading(false);
      setRefreshing(false);
    }
  };

  useEffect(() => {
    void loadAll(false);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    if (tab === 'sessions') {
      void loadSessions();
    } else if (tab === 'audit') {
      void loadAuditLogs();
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [tab]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && editingIdp) {
        setEditingIdp(null);
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [editingIdp]);

  const handleSaveSettings = async (e: React.FormEvent) => {
    e.preventDefault();
    setSavingSettings(true);
    try {
      const num = Number(defaultQuotaValue.trim());
      const multiplier = defaultQuotaUnit === 'GB' ? 1024 * 1024 * 1024 : 1024 * 1024;
      const defaultQuotaBytes =
        defaultQuotaValue.trim() !== '' && Number.isFinite(num) && num > 0
          ? Math.round(num * multiplier)
          : null;
      const saved = await api.updateAdminSettings({
        ...settings,
        defaultQuotaBytes,
      });
      setSettings(saved);
      onSettingsChanged(saved);
      onNotify('success', 'System settings saved (no restart required)');
    } catch (err: unknown) {
      onNotify('error', err instanceof Error ? err.message : 'Failed to save settings');
    } finally {
      setSavingSettings(false);
    }
  };

  const openNewIdp = (kind: 'oidc' | 'ldap') => {
    setTestResult(null);
    setEditingIdp({
      isNew: true,
      id: kind === 'oidc' ? 'authentik' : 'corp-ldap',
      name: kind === 'oidc' ? 'Authentik SSO' : 'Company LDAP',
      kind,
      enabled: true,
      priority: idps.length * 10,
      config: kind === 'oidc' ? { ...DEFAULT_OIDC } : { ...DEFAULT_LDAP },
      secret: '',
      hasSecret: false,
    });
  };

  const openEditIdp = (p: IdentityProviderDto) => {
    setTestResult(null);
    setEditingIdp({
      isNew: false,
      id: p.id,
      name: p.name,
      kind: p.kind,
      enabled: p.enabled,
      priority: p.priority,
      config: {
        ...(p.kind === 'oidc' ? DEFAULT_OIDC : DEFAULT_LDAP),
        ...(p.config || {}),
      },
      secret: '',
      hasSecret: p.hasSecret,
    });
  };

  const handleTestIdp = async () => {
    if (!editingIdp) return;
    setTestingIdp(true);
    setTestResult(null);
    try {
      const res = await api.testAdminIdp({
        id: editingIdp.isNew ? undefined : editingIdp.id,
        kind: editingIdp.kind,
        config: editingIdp.config,
        secret: editingIdp.secret || undefined,
      });
      setTestResult({ ok: true, msg: res.message });
    } catch (err: unknown) {
      setTestResult({
        ok: false,
        msg: err instanceof Error ? err.message : 'Connection test failed',
      });
    } finally {
      setTestingIdp(false);
    }
  };

  const handleSaveIdp = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!editingIdp) return;
    setSavingIdp(true);
    try {
      if (editingIdp.isNew) {
        const created = await api.createAdminIdp({
          id: editingIdp.id,
          name: editingIdp.name,
          kind: editingIdp.kind,
          enabled: editingIdp.enabled,
          priority: editingIdp.priority,
          config: editingIdp.config,
          secret: editingIdp.secret || undefined,
        });
        setIdps((prev) => [...prev, created]);
      } else {
        const updated = await api.updateAdminIdp(editingIdp.id, {
          name: editingIdp.name,
          kind: editingIdp.kind,
          enabled: editingIdp.enabled,
          priority: editingIdp.priority,
          config: editingIdp.config,
          secret: editingIdp.secret || undefined,
        });
        setIdps((prev) => prev.map((p) => (p.id === updated.id ? updated : p)));
      }
      setEditingIdp(null);
      onNotify('success', 'Identity provider saved and active immediately');
    } catch (err: unknown) {
      onNotify('error', err instanceof Error ? err.message : 'Failed to save identity provider');
    } finally {
      setSavingIdp(false);
    }
  };

  const handleDeleteIdp = async (id: string) => {
    try {
      await api.deleteAdminIdp(id);
      setIdps((prev) => prev.filter((p) => p.id !== id));
      onNotify('success', 'Identity provider deleted');
    } catch (err: unknown) {
      onNotify('error', err instanceof Error ? err.message : 'Failed to delete provider');
    }
  };

  const handleToggleIdp = async (p: IdentityProviderDto) => {
    try {
      const updated = await api.updateAdminIdp(p.id, {
        name: p.name,
        kind: p.kind,
        enabled: !p.enabled,
        priority: p.priority,
        config: p.config,
      });
      setIdps((prev) => prev.map((x) => (x.id === updated.id ? updated : x)));
    } catch (err: unknown) {
      onNotify('error', err instanceof Error ? err.message : 'Failed to toggle provider');
    }
  };

  const handleCreateUser = async (payload: {
    username: string;
    displayName: string;
    email: string;
    password: string;
    role: 'user' | 'admin';
    quotaGb: string;
  }): Promise<boolean> => {
    setCreatingUser(true);
    try {
      const parsedQuotaGb = Number(payload.quotaGb.trim());
      const quotaBytes =
        payload.quotaGb.trim() !== '' && Number.isFinite(parsedQuotaGb) && parsedQuotaGb >= 0
          ? Math.round(parsedQuotaGb * 1024 * 1024 * 1024)
          : null;
      const created = await api.createLocalUser({
        username: payload.username,
        displayName: payload.displayName,
        email: payload.email,
        password: payload.password,
        role: payload.role,
        quotaBytes,
      });
      setUsers((prev) => [...prev, created]);
      onNotify('success', `Created user "${created.username}" with home folder`);
      return true;
    } catch (err: unknown) {
      onNotify('error', err instanceof Error ? err.message : 'Failed to create user');
      return false;
    } finally {
      setCreatingUser(false);
    }
  };

  const handleUpdateUser = async (
    id: string,
    patch: {
      role?: 'admin' | 'user';
      disabled?: boolean;
      newPassword?: string;
      revokeAppPasswords?: boolean;
      quotaBytes?: number | null;
      clearQuota?: boolean;
    }
  ) => {
    try {
      const updated = await api.updateAdminUser(id, patch);
      setUsers((prev) => prev.map((u) => (u.id === id ? updated : u)));
      onNotify('success', 'User updated');
    } catch (err: unknown) {
      onNotify('error', err instanceof Error ? err.message : 'Failed to update user');
    }
  };

  const handleDeleteUser = async (u: AdminUserDto, deleteFiles: boolean) => {
    try {
      await api.deleteAdminUser(u.id, { deleteFiles });
      setUsers((prev) => prev.filter((x) => x.id !== u.id));
      onNotify(
        'success',
        deleteFiles
          ? `Deleted user "${u.username}" and Home folder`
          : `Deleted user "${u.username}" (Home folder archived)`
      );
    } catch (err: unknown) {
      onNotify('error', err instanceof Error ? err.message : 'Failed to delete user');
      throw err;
    }
  };

  const effectiveOrigin = (settings.appBaseUrl || window.location.origin).replace(/\/+$/, '');

  const tabs: Array<{
    id: AdminTab;
    label: string;
    icon: typeof ShieldCheck;
    count?: number;
  }> = [
    { id: 'idp', label: 'Identity Providers', icon: ShieldCheck, count: idps.length },
    { id: 'users', label: 'Users & Roles', icon: Users, count: users.length },
    {
      id: 'sessions',
      label: 'Sessions',
      icon: Activity,
      count: sessionsLoaded ? sessions.length : undefined,
    },
    { id: 'audit', label: 'Audit Log', icon: ScrollText },
    { id: 'system', label: 'System', icon: Settings },
  ];

  return (
    <div className="flex-1 shrink-0 bg-zinc-50/40 dark:bg-zinc-950/30">
      <div className="max-w-7xl mx-auto p-4 sm:p-6 pb-20 space-y-5">
        {/* Header */}
        <div className="flex items-center justify-between gap-3 flex-wrap">
          <div>
            <h1 className="text-lg font-semibold text-zinc-900 dark:text-zinc-100 flex items-center gap-2">
              <ShieldCheck className="w-5 h-5 text-blue-600 dark:text-blue-400" />
              Admin Settings
            </h1>
            <p className="text-xs text-zinc-500 dark:text-zinc-400 mt-0.5">
              Manage identity providers, users, quotas, active sessions, audit logs, and backups — applied live without restarting.
            </p>
          </div>
          <button
            onClick={() => void loadAll(true)}
            disabled={loading || refreshing}
            className="h-9 px-3 rounded-lg border border-zinc-200 dark:border-zinc-700 bg-white dark:bg-zinc-900 hover:bg-zinc-100 dark:hover:bg-zinc-800 text-xs font-medium inline-flex items-center gap-1.5 disabled:opacity-60"
          >
            <RefreshCw className={`w-3.5 h-3.5 ${refreshing ? 'animate-spin' : ''}`} />
            Refresh
          </button>
        </div>

        {/* Full-page tabbed workspace */}
        <div className="rounded-2xl border border-zinc-200 dark:border-zinc-800 bg-white dark:bg-zinc-900 overflow-hidden shadow-xs">
          <div className="px-4 sm:px-5 border-b border-zinc-200 dark:border-zinc-800 flex items-center gap-1 bg-zinc-50/70 dark:bg-zinc-950/40 overflow-x-auto no-scrollbar">
            {tabs.map(({ id, label, icon: Icon, count }) => (
              <button
                key={id}
                onClick={() => {
                  setTab(id);
                  setEditingIdp(null);
                }}
                className={`px-3 py-3 text-xs sm:text-sm font-medium flex items-center gap-1.5 border-b-2 transition-colors shrink-0 ${
                  tab === id
                    ? 'border-blue-600 text-blue-600 dark:text-blue-400'
                    : 'border-transparent text-zinc-500 hover:text-zinc-800 dark:hover:text-zinc-200'
                }`}
              >
                <Icon className="w-4 h-4" />
                <span>{label}</span>
                {count !== undefined && (
                  <span
                    className={`ml-0.5 px-1.5 py-0.5 rounded-full text-[10px] font-semibold tabular-nums ${
                      tab === id
                        ? 'bg-blue-100 dark:bg-blue-950 text-blue-700 dark:text-blue-300'
                        : 'bg-zinc-200/80 dark:bg-zinc-800 text-zinc-600 dark:text-zinc-400'
                    }`}
                  >
                    {count}
                  </span>
                )}
              </button>
            ))}
          </div>

          <div className="p-4 sm:p-6">
            {loading ? (
              <div className="flex items-center justify-center py-20 text-zinc-500 gap-2 text-sm">
                <Loader2 className="w-5 h-5 animate-spin" />
                Loading settings...
              </div>
            ) : tab === 'idp' ? (
              <AdminIdpTab
                idps={idps}
                editingIdp={editingIdp}
                setEditingIdp={setEditingIdp}
                savingIdp={savingIdp}
                testingIdp={testingIdp}
                testResult={testResult}
                effectiveOrigin={effectiveOrigin}
                openNewIdp={openNewIdp}
                openEditIdp={openEditIdp}
                handleSaveIdp={handleSaveIdp}
                handleTestIdp={handleTestIdp}
                handleToggleIdp={handleToggleIdp}
                handleDeleteIdp={handleDeleteIdp}
                onNotify={onNotify}
              />
            ) : tab === 'users' ? (
              <AdminUsersTab
                users={users}
                currentUserId={currentUserId}
                onCreateUser={handleCreateUser}
                creatingUser={creatingUser}
                handleUpdateUser={handleUpdateUser}
                handleDeleteUser={handleDeleteUser}
                onNotify={onNotify}
              />
            ) : tab === 'sessions' ? (
              <AdminSessionsTab
                sessions={sessions}
                loadingSessions={loadingSessions}
                loadSessions={loadSessions}
                handleRevokeSession={handleRevokeSession}
              />
            ) : tab === 'audit' ? (
              <AdminAuditTab
                auditLogs={auditLogs}
                loadingAudit={loadingAudit}
                auditAction={auditAction}
                setAuditAction={setAuditAction}
                auditQuery={auditQuery}
                setAuditQuery={setAuditQuery}
                loadAuditLogs={loadAuditLogs}
              />
            ) : (
              <AdminSystemTab
                settings={settings}
                setSettings={setSettings}
                defaultQuotaValue={defaultQuotaValue}
                setDefaultQuotaValue={setDefaultQuotaValue}
                defaultQuotaUnit={defaultQuotaUnit}
                setDefaultQuotaUnit={setDefaultQuotaUnit}
                savingSettings={savingSettings}
                handleSaveSettings={handleSaveSettings}
                onNotify={onNotify}
              />
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
