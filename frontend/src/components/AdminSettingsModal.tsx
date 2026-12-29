import { useEffect, useState } from 'react';
import {
  Activity,
  CheckCircle2,
  Copy,
  KeyRound,
  Loader2,
  Pencil,
  Plus,
  RefreshCw,
  ScrollText,
  Settings,
  ShieldCheck,
  Trash2,
  UserPlus,
  Users,
  X,
  Zap,
} from 'lucide-react';
import { api, formatBytes, formatDate } from '../api';
import type {
  ActiveSessionDto,
  AdminUserDto,
  AuditLogEntryDto,
  IdentityProviderDto,
  RuntimeSettingsDto,
} from '../types';

interface AdminSettingsModalProps {
  currentUserId: string;
  onClose: () => void;
  onNotify: (type: 'success' | 'error', msg: string) => void;
  onSettingsChanged: (settings: RuntimeSettingsDto) => void;
}

type Tab = 'idp' | 'users' | 'sessions' | 'audit' | 'system';

const DEFAULT_OIDC = {
  issuerUrl: '',
  clientId: '',
  scopes: 'openid profile email',
  redirectUrl: '',
  usernameClaim: 'preferred_username',
  groupsClaim: 'groups',
  allowedGroup: '',
  adminGroup: '',
};

const DEFAULT_LDAP = {
  url: 'ldaps://ldap.example.com:636',
  startTls: false,
  skipTlsVerify: false,
  bindDn: '',
  directBindTemplate: '',
  userBaseDn: 'ou=users,dc=example,dc=com',
  userFilter: '(&(objectClass=person)(|(uid={username})(mail={username})(sAMAccountName={username})))',
  attrUsername: 'uid',
  attrDisplayName: 'cn',
  attrEmail: 'mail',
  attrGroups: 'memberOf',
  allowedGroup: '',
  adminGroup: '',
};

export function AdminSettingsModal({
  currentUserId,
  onClose,
  onNotify,
  onSettingsChanged,
}: AdminSettingsModalProps) {
  const [tab, setTab] = useState<Tab>('idp');
  const [loading, setLoading] = useState(true);

  const [settings, setSettings] = useState<RuntimeSettingsDto>({
    appName: 'Ferrodrive',
    appBaseUrl: '',
    localAuthEnabled: true,
    allowPublicShares: true,
    trashRetentionDays: 30,
    defaultQuotaBytes: null,
  });
  const [defaultQuotaValue, setDefaultQuotaValue] = useState('');
  const [defaultQuotaUnit, setDefaultQuotaUnit] = useState<'MB' | 'GB'>('GB');
  const [savingSettings, setSavingSettings] = useState(false);

  const [idps, setIdps] = useState<IdentityProviderDto[]>([]);
  const [editingIdp, setEditingIdp] = useState<{
    isNew: boolean;
    id: string;
    name: string;
    kind: 'oidc' | 'ldap';
    enabled: boolean;
    priority: number;
    config: Record<string, any>;
    secret: string;
    hasSecret: boolean;
  } | null>(null);
  const [savingIdp, setSavingIdp] = useState(false);
  const [testingIdp, setTestingIdp] = useState(false);
  const [testResult, setTestResult] = useState<{ ok: boolean; msg: string } | null>(null);

  const [users, setUsers] = useState<AdminUserDto[]>([]);
  const [editingQuotaUserId, setEditingQuotaUserId] = useState<string | null>(null);
  const [quotaMode, setQuotaMode] = useState<'default' | 'unlimited' | 'custom'>('default');
  const [quotaValue, setQuotaValue] = useState('1');
  const [quotaUnit, setQuotaUnit] = useState<'MB' | 'GB'>('GB');
  const [showNewUser, setShowNewUser] = useState(false);
  const [newUser, setNewUser] = useState({
    username: '',
    displayName: '',
    email: '',
    password: '',
    role: 'user' as 'user' | 'admin',
    quotaGb: '',
  });
  const [creatingUser, setCreatingUser] = useState(false);

  const [sessions, setSessions] = useState<ActiveSessionDto[]>([]);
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
    } catch (err: any) {
      onNotify('error', err?.message || 'Failed to load sessions');
    } finally {
      setLoadingSessions(false);
    }
  };

  const loadAuditLogs = async (action = auditAction, q = auditQuery) => {
    setLoadingAudit(true);
    try {
      const res = await api.listAdminAuditLogs({ limit: 150, action, q });
      setAuditLogs(res.logs);
    } catch (err: any) {
      onNotify('error', err?.message || 'Failed to load audit logs');
    } finally {
      setLoadingAudit(false);
    }
  };

  const handleRevokeSession = async (id: string) => {
    try {
      await api.revokeAdminSession(id);
      setSessions((prev) => prev.filter((s) => s.id !== id));
      onNotify('success', 'Session revoked');
    } catch (err: any) {
      onNotify('error', err?.message || 'Failed to revoke session');
    }
  };

  const loadAll = async () => {
    setLoading(true);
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
    } catch (err: any) {
      onNotify('error', err?.message || 'Failed to load admin settings');
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    loadAll();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        if (editingIdp) setEditingIdp(null);
        else onClose();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [editingIdp, onClose]);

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
    } catch (err: any) {
      onNotify('error', err?.message || 'Failed to save settings');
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
    } catch (err: any) {
      setTestResult({ ok: false, msg: err?.message || 'Connection test failed' });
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
    } catch (err: any) {
      onNotify('error', err?.message || 'Failed to save identity provider');
    } finally {
      setSavingIdp(false);
    }
  };

  const handleDeleteIdp = async (id: string) => {
    try {
      await api.deleteAdminIdp(id);
      setIdps((prev) => prev.filter((p) => p.id !== id));
      onNotify('success', 'Identity provider deleted');
    } catch (err: any) {
      onNotify('error', err?.message || 'Failed to delete provider');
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
    } catch (err: any) {
      onNotify('error', err?.message || 'Failed to toggle provider');
    }
  };

  const handleCreateUser = async (e: React.FormEvent) => {
    e.preventDefault();
    setCreatingUser(true);
    try {
      const parsedQuotaGb = Number(newUser.quotaGb.trim());
      const quotaBytes =
        newUser.quotaGb.trim() !== '' && Number.isFinite(parsedQuotaGb) && parsedQuotaGb >= 0
          ? Math.round(parsedQuotaGb * 1024 * 1024 * 1024)
          : null;
      const created = await api.createLocalUser({
        username: newUser.username,
        displayName: newUser.displayName,
        email: newUser.email,
        password: newUser.password,
        role: newUser.role,
        quotaBytes,
      });
      setUsers((prev) => [...prev, created]);
      setNewUser({
        username: '',
        displayName: '',
        email: '',
        password: '',
        role: 'user',
        quotaGb: '',
      });
      setShowNewUser(false);
      onNotify('success', `Created user "${created.username}" with home folder`);
    } catch (err: any) {
      onNotify('error', err?.message || 'Failed to create user');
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
      quotaBytes?: number | null;
      clearQuota?: boolean;
    }
  ) => {
    try {
      const updated = await api.updateAdminUser(id, patch);
      setUsers((prev) => prev.map((u) => (u.id === id ? updated : u)));
      onNotify('success', 'User updated');
    } catch (err: any) {
      onNotify('error', err?.message || 'Failed to update user');
    }
  };

  const handleDeleteUser = async (u: AdminUserDto) => {
    if (!window.confirm(`Delete user "${u.username}" from Ferrodrive? Raw files in /data/users/${u.rootFolder} will remain untouched on disk.`)) {
      return;
    }
    try {
      await api.deleteAdminUser(u.id);
      setUsers((prev) => prev.filter((x) => x.id !== u.id));
      onNotify('success', `Deleted user "${u.username}"`);
    } catch (err: any) {
      onNotify('error', err?.message || 'Failed to delete user');
    }
  };

  const effectiveOrigin = (settings.appBaseUrl || window.location.origin).replace(/\/+$/, '');

  return (
    <div
      className="fixed inset-0 z-50 bg-black/55 backdrop-blur-xs flex items-center justify-center p-3 sm:p-5"
      onClick={onClose}
    >
      <div
        className="w-full max-w-4xl rounded-2xl border border-zinc-200 dark:border-zinc-700 bg-white dark:bg-zinc-900 shadow-2xl overflow-hidden flex flex-col max-h-[90vh]"
        onClick={(e) => e.stopPropagation()}
      >
        {/* Header */}
        <div className="px-5 py-4 border-b border-zinc-200 dark:border-zinc-800 flex items-center justify-between">
          <div className="flex items-center gap-2.5">
            <Settings className="w-5 h-5 text-blue-500" />
            <div>
              <h2 className="font-semibold text-sm">Admin Settings</h2>
              <p className="text-[11px] text-zinc-500 dark:text-zinc-400">
                Changes are persisted to SQLite and applied live without restarting the server
              </p>
            </div>
          </div>
          <button
            onClick={onClose}
            className="p-1.5 rounded-lg text-zinc-500 hover:bg-zinc-100 dark:hover:bg-zinc-800"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        {/* Tabs */}
        <div className="px-5 border-b border-zinc-200 dark:border-zinc-800 flex items-center gap-1 bg-zinc-50/70 dark:bg-zinc-950/40 overflow-x-auto no-scrollbar">
          {(
            [
              { id: 'idp', label: 'Identity Providers', icon: ShieldCheck },
              { id: 'users', label: 'Users & Roles', icon: Users },
              { id: 'sessions', label: 'Sessions', icon: Activity },
              { id: 'audit', label: 'Audit Log', icon: ScrollText },
              { id: 'system', label: 'System', icon: Settings },
            ] as const
          ).map(({ id, label, icon: Icon }) => (
            <button
              key={id}
              onClick={() => {
                setTab(id);
                setEditingIdp(null);
                if (id === 'sessions') void loadSessions();
                if (id === 'audit') void loadAuditLogs();
              }}
              className={`px-3 py-2.5 text-xs sm:text-sm font-medium flex items-center gap-1.5 border-b-2 transition-colors shrink-0 ${
                tab === id
                  ? 'border-blue-600 text-blue-600 dark:text-blue-400'
                  : 'border-transparent text-zinc-500 hover:text-zinc-800 dark:hover:text-zinc-200'
              }`}
            >
              <Icon className="w-4 h-4" />
              <span>{label}</span>
            </button>
          ))}
        </div>

        {/* Body */}
        <div className="flex-1 overflow-y-auto p-5">
          {loading ? (
            <div className="flex items-center justify-center py-16 text-zinc-500 gap-2 text-sm">
              <Loader2 className="w-5 h-5 animate-spin" />
              Loading settings...
            </div>
          ) : tab === 'idp' ? (
            editingIdp ? (
              <form onSubmit={handleSaveIdp} className="space-y-4">
                <div className="flex items-center justify-between">
                  <h3 className="font-semibold text-sm">
                    {editingIdp.isNew ? 'Add' : 'Edit'}{' '}
                    {editingIdp.kind === 'oidc' ? 'OpenID Connect (OIDC)' : 'LDAP / Active Directory'}{' '}
                    Provider
                  </h3>
                  <button
                    type="button"
                    onClick={() => setEditingIdp(null)}
                    className="text-xs text-zinc-500 hover:text-zinc-800 dark:hover:text-zinc-200"
                  >
                    ← Back to list
                  </button>
                </div>

                <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
                  <label className="block sm:col-span-1">
                    <span className="text-xs text-zinc-600 dark:text-zinc-400">Provider ID (slug)</span>
                    <input
                      type="text"
                      required
                      disabled={!editingIdp.isNew}
                      value={editingIdp.id}
                      onChange={(e) => setEditingIdp({ ...editingIdp, id: e.target.value })}
                      className="mt-1 w-full h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950 disabled:opacity-60 font-mono"
                    />
                  </label>
                  <label className="block sm:col-span-1">
                    <span className="text-xs text-zinc-600 dark:text-zinc-400">Display Name</span>
                    <input
                      type="text"
                      required
                      value={editingIdp.name}
                      onChange={(e) => setEditingIdp({ ...editingIdp, name: e.target.value })}
                      className="mt-1 w-full h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950"
                    />
                  </label>
                  <label className="block sm:col-span-1">
                    <span className="text-xs text-zinc-600 dark:text-zinc-400">Sort Priority</span>
                    <input
                      type="number"
                      value={editingIdp.priority}
                      onChange={(e) =>
                        setEditingIdp({ ...editingIdp, priority: parseInt(e.target.value || '0', 10) })
                      }
                      className="mt-1 w-full h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950"
                    />
                  </label>
                </div>

                {editingIdp.kind === 'oidc' ? (
                  <div className="space-y-3 rounded-xl border border-zinc-200 dark:border-zinc-800 p-4 bg-zinc-50/50 dark:bg-zinc-950/30">
                    <div className="p-2.5 rounded-lg bg-blue-50 dark:bg-blue-950/40 border border-blue-200 dark:border-blue-900 text-xs flex items-center justify-between gap-2">
                      <div className="min-w-0">
                        <span className="font-medium text-blue-700 dark:text-blue-300">Callback URL: </span>
                        <code className="font-mono break-all text-blue-800 dark:text-blue-200">
                          {effectiveOrigin}/api/auth/oidc/{editingIdp.id || 'provider'}/callback
                        </code>
                      </div>
                      <button
                        type="button"
                        onClick={() => {
                          navigator.clipboard
                            .writeText(`${effectiveOrigin}/api/auth/oidc/${editingIdp.id}/callback`)
                            .catch(() => {});
                          onNotify('success', 'Callback URL copied');
                        }}
                        className="p-1.5 rounded hover:bg-blue-200/50 dark:hover:bg-blue-900/50 text-blue-600 shrink-0"
                        title="Copy Callback URL"
                      >
                        <Copy className="w-3.5 h-3.5" />
                      </button>
                    </div>

                    <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                      <label className="block sm:col-span-2">
                        <span className="text-xs text-zinc-600 dark:text-zinc-400">Issuer URL</span>
                        <input
                          type="url"
                          required
                          placeholder="https://auth.example.com/application/o/ferrodrive/"
                          value={editingIdp.config.issuerUrl || ''}
                          onChange={(e) =>
                            setEditingIdp({
                              ...editingIdp,
                              config: { ...editingIdp.config, issuerUrl: e.target.value },
                            })
                          }
                          className="mt-1 w-full h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950"
                        />
                      </label>
                      <label className="block">
                        <span className="text-xs text-zinc-600 dark:text-zinc-400">Client ID</span>
                        <input
                          type="text"
                          required
                          value={editingIdp.config.clientId || ''}
                          onChange={(e) =>
                            setEditingIdp({
                              ...editingIdp,
                              config: { ...editingIdp.config, clientId: e.target.value },
                            })
                          }
                          className="mt-1 w-full h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950"
                        />
                      </label>
                      <label className="block">
                        <span className="text-xs text-zinc-600 dark:text-zinc-400">
                          Client Secret {editingIdp.hasSecret ? '(leave blank to keep existing)' : ''}
                        </span>
                        <input
                          type="password"
                          value={editingIdp.secret}
                          onChange={(e) => setEditingIdp({ ...editingIdp, secret: e.target.value })}
                          placeholder={editingIdp.hasSecret ? '••••••••' : 'Optional for public PKCE'}
                          className="mt-1 w-full h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950"
                        />
                      </label>
                      <label className="block">
                        <span className="text-xs text-zinc-600 dark:text-zinc-400">Scopes</span>
                        <input
                          type="text"
                          value={editingIdp.config.scopes || 'openid profile email'}
                          onChange={(e) =>
                            setEditingIdp({
                              ...editingIdp,
                              config: { ...editingIdp.config, scopes: e.target.value },
                            })
                          }
                          className="mt-1 w-full h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950"
                        />
                      </label>
                      <label className="block">
                        <span className="text-xs text-zinc-600 dark:text-zinc-400">Groups Claim</span>
                        <input
                          type="text"
                          value={editingIdp.config.groupsClaim || 'groups'}
                          onChange={(e) =>
                            setEditingIdp({
                              ...editingIdp,
                              config: { ...editingIdp.config, groupsClaim: e.target.value },
                            })
                          }
                          className="mt-1 w-full h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950"
                        />
                      </label>
                      <label className="block">
                        <span className="text-xs text-zinc-600 dark:text-zinc-400">Allowed Group (optional)</span>
                        <input
                          type="text"
                          value={editingIdp.config.allowedGroup || ''}
                          onChange={(e) =>
                            setEditingIdp({
                              ...editingIdp,
                              config: { ...editingIdp.config, allowedGroup: e.target.value || null },
                            })
                          }
                          className="mt-1 w-full h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950"
                        />
                      </label>
                      <label className="block">
                        <span className="text-xs text-zinc-600 dark:text-zinc-400">Admin Group (optional)</span>
                        <input
                          type="text"
                          value={editingIdp.config.adminGroup || ''}
                          onChange={(e) =>
                            setEditingIdp({
                              ...editingIdp,
                              config: { ...editingIdp.config, adminGroup: e.target.value || null },
                            })
                          }
                          className="mt-1 w-full h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950"
                        />
                      </label>
                    </div>
                  </div>
                ) : (
                  <div className="space-y-3 rounded-xl border border-zinc-200 dark:border-zinc-800 p-4 bg-zinc-50/50 dark:bg-zinc-950/30">
                    <div className="flex items-center gap-2 text-xs">
                      <span className="text-zinc-500">Quick presets:</span>
                      <button
                        type="button"
                        onClick={() =>
                          setEditingIdp({
                            ...editingIdp,
                            config: {
                              ...editingIdp.config,
                              userFilter: '(&(objectClass=inetOrgPerson)(|(uid={username})(mail={username})))',
                              attrUsername: 'uid',
                              attrDisplayName: 'cn',
                              attrEmail: 'mail',
                              attrGroups: 'memberOf',
                            },
                          })
                        }
                        className="px-2 py-1 rounded bg-zinc-200 dark:bg-zinc-800 hover:bg-zinc-300 dark:hover:bg-zinc-700"
                      >
                        OpenLDAP / Authentik
                      </button>
                      <button
                        type="button"
                        onClick={() =>
                          setEditingIdp({
                            ...editingIdp,
                            config: {
                              ...editingIdp.config,
                              userFilter: '(&(objectClass=user)(|(sAMAccountName={username})(mail={username})))',
                              attrUsername: 'sAMAccountName',
                              attrDisplayName: 'displayName',
                              attrEmail: 'mail',
                              attrGroups: 'memberOf',
                            },
                          })
                        }
                        className="px-2 py-1 rounded bg-zinc-200 dark:bg-zinc-800 hover:bg-zinc-300 dark:hover:bg-zinc-700"
                      >
                        Active Directory
                      </button>
                    </div>

                    <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                      <label className="block sm:col-span-2">
                        <span className="text-xs text-zinc-600 dark:text-zinc-400">
                          Server URL (ldaps:// or ldap://)
                        </span>
                        <input
                          type="text"
                          required
                          value={editingIdp.config.url || ''}
                          onChange={(e) =>
                            setEditingIdp({
                              ...editingIdp,
                              config: { ...editingIdp.config, url: e.target.value },
                            })
                          }
                          className="mt-1 w-full h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950 font-mono"
                        />
                      </label>

                      <div className="sm:col-span-2 flex items-center gap-5 text-xs">
                        <label className="flex items-center gap-2 cursor-pointer">
                          <input
                            type="checkbox"
                            checked={!!editingIdp.config.startTls}
                            onChange={(e) =>
                              setEditingIdp({
                                ...editingIdp,
                                config: { ...editingIdp.config, startTls: e.target.checked },
                              })
                            }
                            className="accent-blue-600"
                          />
                          Use StartTLS (for ldap:// port 389)
                        </label>
                        <label className="flex items-center gap-2 cursor-pointer">
                          <input
                            type="checkbox"
                            checked={!!editingIdp.config.skipTlsVerify}
                            onChange={(e) =>
                              setEditingIdp({
                                ...editingIdp,
                                config: { ...editingIdp.config, skipTlsVerify: e.target.checked },
                              })
                            }
                            className="accent-blue-600"
                          />
                          Skip TLS cert verify (self-signed lab cert)
                        </label>
                      </div>

                      <label className="block">
                        <span className="text-xs text-zinc-600 dark:text-zinc-400">
                          Service Bind DN (recommended)
                        </span>
                        <input
                          type="text"
                          placeholder="cn=readonly,dc=example,dc=com"
                          value={editingIdp.config.bindDn || ''}
                          onChange={(e) =>
                            setEditingIdp({
                              ...editingIdp,
                              config: { ...editingIdp.config, bindDn: e.target.value },
                            })
                          }
                          className="mt-1 w-full h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950 font-mono"
                        />
                      </label>
                      <label className="block">
                        <span className="text-xs text-zinc-600 dark:text-zinc-400">
                          Bind Password {editingIdp.hasSecret ? '(leave blank to keep)' : ''}
                        </span>
                        <input
                          type="password"
                          value={editingIdp.secret}
                          onChange={(e) => setEditingIdp({ ...editingIdp, secret: e.target.value })}
                          placeholder={editingIdp.hasSecret ? '••••••••' : ''}
                          className="mt-1 w-full h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950"
                        />
                      </label>

                      <label className="block sm:col-span-2">
                        <span className="text-xs text-zinc-600 dark:text-zinc-400">User Base DN</span>
                        <input
                          type="text"
                          placeholder="ou=users,dc=example,dc=com"
                          value={editingIdp.config.userBaseDn || ''}
                          onChange={(e) =>
                            setEditingIdp({
                              ...editingIdp,
                              config: { ...editingIdp.config, userBaseDn: e.target.value },
                            })
                          }
                          className="mt-1 w-full h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950 font-mono"
                        />
                      </label>

                      <label className="block sm:col-span-2">
                        <span className="text-xs text-zinc-600 dark:text-zinc-400">User Search Filter</span>
                        <input
                          type="text"
                          value={editingIdp.config.userFilter || ''}
                          onChange={(e) =>
                            setEditingIdp({
                              ...editingIdp,
                              config: { ...editingIdp.config, userFilter: e.target.value },
                            })
                          }
                          className="mt-1 w-full h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950 font-mono"
                        />
                      </label>

                      <label className="block sm:col-span-2">
                        <span className="text-xs text-zinc-600 dark:text-zinc-400">
                          Direct Bind DN Template (optional alternative to Service Bind + Search)
                        </span>
                        <input
                          type="text"
                          placeholder="uid={username},ou=users,dc=example,dc=com"
                          value={editingIdp.config.directBindTemplate || ''}
                          onChange={(e) =>
                            setEditingIdp({
                              ...editingIdp,
                              config: { ...editingIdp.config, directBindTemplate: e.target.value },
                            })
                          }
                          className="mt-1 w-full h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950 font-mono"
                        />
                      </label>

                      <label className="block">
                        <span className="text-xs text-zinc-600 dark:text-zinc-400">Allowed Group (DN or CN)</span>
                        <input
                          type="text"
                          value={editingIdp.config.allowedGroup || ''}
                          onChange={(e) =>
                            setEditingIdp({
                              ...editingIdp,
                              config: { ...editingIdp.config, allowedGroup: e.target.value || null },
                            })
                          }
                          className="mt-1 w-full h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950"
                        />
                      </label>
                      <label className="block">
                        <span className="text-xs text-zinc-600 dark:text-zinc-400">Admin Group (DN or CN)</span>
                        <input
                          type="text"
                          value={editingIdp.config.adminGroup || ''}
                          onChange={(e) =>
                            setEditingIdp({
                              ...editingIdp,
                              config: { ...editingIdp.config, adminGroup: e.target.value || null },
                            })
                          }
                          className="mt-1 w-full h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950"
                        />
                      </label>
                    </div>
                  </div>
                )}

                {testResult && (
                  <div
                    className={`p-3 rounded-lg text-xs border ${
                      testResult.ok
                        ? 'bg-emerald-50 dark:bg-emerald-950/30 border-emerald-200 dark:border-emerald-900 text-emerald-700 dark:text-emerald-300'
                        : 'bg-red-50 dark:bg-red-950/30 border-red-200 dark:border-red-900 text-red-700 dark:text-red-300'
                    }`}
                  >
                    {testResult.msg}
                  </div>
                )}

                <div className="flex items-center justify-between pt-2">
                  <label className="flex items-center gap-2 text-xs font-medium cursor-pointer">
                    <input
                      type="checkbox"
                      checked={editingIdp.enabled}
                      onChange={(e) => setEditingIdp({ ...editingIdp, enabled: e.target.checked })}
                      className="accent-blue-600"
                    />
                    Enabled
                  </label>
                  <div className="flex items-center gap-2">
                    <button
                      type="button"
                      onClick={handleTestIdp}
                      disabled={testingIdp}
                      className="h-9 px-3 rounded-lg border border-zinc-300 dark:border-zinc-700 hover:bg-zinc-100 dark:hover:bg-zinc-800 text-xs font-medium flex items-center gap-1.5"
                    >
                      {testingIdp ? (
                        <Loader2 className="w-3.5 h-3.5 animate-spin" />
                      ) : (
                        <Zap className="w-3.5 h-3.5 text-amber-500" />
                      )}
                      Test Connection
                    </button>
                    <button
                      type="submit"
                      disabled={savingIdp}
                      className="h-9 px-4 rounded-lg bg-blue-600 hover:bg-blue-700 disabled:opacity-60 text-white text-xs font-medium flex items-center gap-1.5"
                    >
                      {savingIdp && <Loader2 className="w-3.5 h-3.5 animate-spin" />}
                      Save Provider
                    </button>
                  </div>
                </div>
              </form>
            ) : (
              <div className="space-y-4">
                <div className="flex items-center justify-between flex-wrap gap-2">
                  <p className="text-xs text-zinc-500 dark:text-zinc-400">
                    Connect multiple OpenID Connect (Authentik, Keycloak, Pocket ID) or LDAP / AD directories simultaneously.
                  </p>
                  <div className="flex items-center gap-2">
                    <button
                      onClick={() => openNewIdp('oidc')}
                      className="h-8 px-3 rounded-lg bg-blue-600 hover:bg-blue-700 text-white text-xs font-medium flex items-center gap-1.5"
                    >
                      <Plus className="w-3.5 h-3.5" />
                      Add OIDC
                    </button>
                    <button
                      onClick={() => openNewIdp('ldap')}
                      className="h-8 px-3 rounded-lg border border-zinc-300 dark:border-zinc-700 hover:bg-zinc-100 dark:hover:bg-zinc-800 text-xs font-medium flex items-center gap-1.5"
                    >
                      <Plus className="w-3.5 h-3.5" />
                      Add LDAP
                    </button>
                  </div>
                </div>

                {idps.length === 0 ? (
                  <div className="text-center py-12 border border-dashed border-zinc-200 dark:border-zinc-800 rounded-xl text-sm text-zinc-500">
                    No external identity providers configured yet. Local account login is active.
                  </div>
                ) : (
                  <div className="space-y-2">
                    {idps.map((p) => (
                      <div
                        key={p.id}
                        className="rounded-xl border border-zinc-200 dark:border-zinc-800 p-3.5 flex items-center justify-between gap-3"
                      >
                        <div className="min-w-0">
                          <div className="flex items-center gap-2">
                            <span className="font-semibold text-sm truncate">{p.name}</span>
                            <span
                              className={`text-[10px] font-semibold uppercase px-1.5 py-0.5 rounded ${
                                p.kind === 'oidc'
                                  ? 'bg-blue-100 text-blue-700 dark:bg-blue-950 dark:text-blue-300'
                                  : 'bg-purple-100 text-purple-700 dark:bg-purple-950 dark:text-purple-300'
                              }`}
                            >
                              {p.kind}
                            </span>
                            {!p.enabled && (
                              <span className="text-[10px] px-1.5 py-0.5 rounded bg-zinc-200 dark:bg-zinc-800 text-zinc-500">
                                Disabled
                              </span>
                            )}
                          </div>
                          <div className="text-[11px] text-zinc-500 dark:text-zinc-400 font-mono truncate mt-0.5">
                            id: {p.id} ·{' '}
                            {p.kind === 'oidc'
                              ? (p.config as any).issuerUrl
                              : (p.config as any).url}
                          </div>
                        </div>

                        <div className="flex items-center gap-1.5 shrink-0">
                          <button
                            onClick={() => handleToggleIdp(p)}
                            className={`h-7 px-2.5 rounded-md text-[11px] font-medium border transition-colors ${
                              p.enabled
                                ? 'border-emerald-300 text-emerald-700 dark:border-emerald-800 dark:text-emerald-300'
                                : 'border-zinc-300 text-zinc-500 dark:border-zinc-700'
                            }`}
                          >
                            {p.enabled ? 'Enabled' : 'Disabled'}
                          </button>
                          <button
                            onClick={() => openEditIdp(p)}
                            className="p-1.5 rounded-lg hover:bg-zinc-100 dark:hover:bg-zinc-800 text-zinc-600 dark:text-zinc-300"
                            title="Edit"
                          >
                            <Pencil className="w-4 h-4" />
                          </button>
                          <button
                            onClick={() => handleDeleteIdp(p.id)}
                            className="p-1.5 rounded-lg hover:bg-red-50 dark:hover:bg-red-950/30 text-red-500"
                            title="Delete"
                          >
                            <Trash2 className="w-4 h-4" />
                          </button>
                        </div>
                      </div>
                    ))}
                  </div>
                )}
              </div>
            )
          ) : tab === 'users' ? (
            <div className="space-y-4">
              <div className="flex items-center justify-between gap-2">
                <p className="text-xs text-zinc-500 dark:text-zinc-400">
                  Every user owns an isolated Linux-style Home folder under <code className="font-mono">/data/users/&lt;folder&gt;</code>.
                </p>
                <button
                  onClick={() => setShowNewUser((s) => !s)}
                  className="h-8 px-3 rounded-lg bg-blue-600 hover:bg-blue-700 text-white text-xs font-medium flex items-center gap-1.5 shrink-0"
                >
                  <UserPlus className="w-3.5 h-3.5" />
                  New Local User
                </button>
              </div>

              {showNewUser && (
                <form
                  onSubmit={handleCreateUser}
                  className="rounded-xl border border-zinc-200 dark:border-zinc-800 bg-zinc-50 dark:bg-zinc-950/50 p-4 grid grid-cols-1 sm:grid-cols-2 gap-3"
                >
                  <input
                    required
                    placeholder="Username (e.g. alice)"
                    value={newUser.username}
                    onChange={(e) => setNewUser({ ...newUser, username: e.target.value })}
                    className="h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-900"
                  />
                  <input
                    placeholder="Display Name"
                    value={newUser.displayName}
                    onChange={(e) => setNewUser({ ...newUser, displayName: e.target.value })}
                    className="h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-900"
                  />
                  <input
                    type="email"
                    placeholder="Email (optional)"
                    value={newUser.email}
                    onChange={(e) => setNewUser({ ...newUser, email: e.target.value })}
                    className="h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-900"
                  />
                  <input
                    type="password"
                    required
                    minLength={8}
                    placeholder="Password (min 8 chars)"
                    value={newUser.password}
                    onChange={(e) => setNewUser({ ...newUser, password: e.target.value })}
                    className="h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-900"
                  />
                  <div className="sm:col-span-2 flex items-center justify-between gap-2 flex-wrap">
                    <div className="flex items-center gap-2">
                      <select
                        value={newUser.role}
                        onChange={(e) =>
                          setNewUser({ ...newUser, role: e.target.value as 'user' | 'admin' })
                        }
                        className="h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-900"
                      >
                        <option value="user">Role: User</option>
                        <option value="admin">Role: Admin</option>
                      </select>
                      <input
                        type="number"
                        min={0}
                        step="0.5"
                        placeholder="Quota GB (blank=default, 0=unlimited)"
                        value={newUser.quotaGb}
                        onChange={(e) => setNewUser({ ...newUser, quotaGb: e.target.value })}
                        className="h-9 w-56 px-2.5 text-xs rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-900"
                      />
                    </div>
                    <div className="flex gap-2">
                      <button
                        type="button"
                        onClick={() => setShowNewUser(false)}
                        className="h-9 px-3 rounded-lg text-xs hover:bg-zinc-200 dark:hover:bg-zinc-800"
                      >
                        Cancel
                      </button>
                      <button
                        type="submit"
                        disabled={creatingUser}
                        className="h-9 px-4 rounded-lg bg-blue-600 hover:bg-blue-700 text-white text-xs font-medium flex items-center gap-1.5"
                      >
                        {creatingUser && <Loader2 className="w-3.5 h-3.5 animate-spin" />}
                        Create User
                      </button>
                    </div>
                  </div>
                </form>
              )}

              <div className="overflow-x-auto rounded-xl border border-zinc-200 dark:border-zinc-800">
                <table className="w-full text-xs">
                  <thead className="bg-zinc-50 dark:bg-zinc-950/50 border-b border-zinc-200 dark:border-zinc-800 text-zinc-500">
                    <tr className="text-left">
                      <th className="py-2.5 px-3">User</th>
                      <th className="py-2.5 px-3">Source</th>
                      <th className="py-2.5 px-3">Home Folder</th>
                      <th className="py-2.5 px-3">Storage / Quota</th>
                      <th className="py-2.5 px-3">Role</th>
                      <th className="py-2.5 px-3">Status</th>
                      <th className="py-2.5 px-3 text-right">Actions</th>
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-zinc-100 dark:divide-zinc-800">
                    {users.map((u) => {
                      const isSelf = u.id === currentUserId;
                      return (
                        <tr key={u.id}>
                          <td className="py-2.5 px-3">
                            <div className="font-medium text-zinc-900 dark:text-zinc-100">
                              {u.displayName}{' '}
                              {isSelf && <span className="text-[10px] text-blue-500">(you)</span>}
                            </div>
                            <div className="text-[11px] text-zinc-500">
                              {u.username}
                              {u.email ? ` · ${u.email}` : ''}
                            </div>
                          </td>
                          <td className="py-2.5 px-3 uppercase font-medium text-zinc-500">
                            {u.authProvider}
                          </td>
                          <td className="py-2.5 px-3 font-mono text-zinc-600 dark:text-zinc-400">
                            /users/{u.rootFolder}
                          </td>
                          <td className="py-2.5 px-3 whitespace-nowrap">
                            {(() => {
                              const used = u.usedBytes ?? 0;
                              const eff = u.effectiveQuotaBytes && u.effectiveQuotaBytes > 0 ? u.effectiveQuotaBytes : null;
                              const pct = eff ? Math.min(100, Math.max(0, (used / eff) * 100)) : 0;
                              const barColor = pct >= 95 ? 'bg-red-500' : pct >= 80 ? 'bg-amber-500' : 'bg-blue-500';
                              if (editingQuotaUserId === u.id) {
                                return (
                                  <div className="p-2 rounded-lg border border-blue-300 dark:border-blue-800 bg-blue-50/40 dark:bg-blue-950/20 space-y-1.5 min-w-[200px]">
                                    <select
                                      aria-label={`Quota mode for ${u.username}`}
                                      value={quotaMode}
                                      onChange={(e) => setQuotaMode(e.target.value as 'default' | 'unlimited' | 'custom')}
                                      className="w-full h-7 px-1.5 text-[11px] rounded border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-900"
                                    >
                                      <option value="default">Use System Default</option>
                                      <option value="unlimited">Unlimited</option>
                                      <option value="custom">Custom Limit</option>
                                    </select>
                                    {quotaMode === 'custom' && (
                                      <div className="flex items-center gap-1">
                                        <input
                                          type="number"
                                          min="1"
                                          step="any"
                                          aria-label={`Quota value for ${u.username}`}
                                          value={quotaValue}
                                          onChange={(e) => setQuotaValue(e.target.value)}
                                          className="w-20 h-7 px-1.5 text-[11px] rounded border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-900 tabular-nums"
                                        />
                                        <select
                                          aria-label={`Quota unit for ${u.username}`}
                                          value={quotaUnit}
                                          onChange={(e) => setQuotaUnit(e.target.value as 'MB' | 'GB')}
                                          className="h-7 px-1.5 text-[11px] rounded border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-900"
                                        >
                                          <option value="MB">MB</option>
                                          <option value="GB">GB</option>
                                        </select>
                                      </div>
                                    )}
                                    <div className="flex items-center gap-1">
                                      <button
                                        type="button"
                                        onClick={async () => {
                                          if (quotaMode === 'default') {
                                            await handleUpdateUser(u.id, { clearQuota: true });
                                          } else if (quotaMode === 'unlimited') {
                                            await handleUpdateUser(u.id, { quotaBytes: 0 });
                                          } else {
                                            const n = Number(quotaValue.trim());
                                            if (!Number.isFinite(n) || n <= 0) {
                                              onNotify('error', 'Enter a positive quota size');
                                              return;
                                            }
                                            const mult = quotaUnit === 'GB' ? 1024 * 1024 * 1024 : 1024 * 1024;
                                            await handleUpdateUser(u.id, { quotaBytes: Math.round(n * mult) });
                                          }
                                          setEditingQuotaUserId(null);
                                        }}
                                        className="px-2 py-0.5 rounded bg-blue-600 hover:bg-blue-700 text-white text-[11px] font-medium"
                                      >
                                        Save
                                      </button>
                                      <button
                                        type="button"
                                        onClick={() => setEditingQuotaUserId(null)}
                                        className="px-2 py-0.5 rounded border border-zinc-300 dark:border-zinc-700 text-[11px]"
                                      >
                                        Cancel
                                      </button>
                                    </div>
                                  </div>
                                );
                              }
                              return (
                                <button
                                  type="button"
                                  onClick={() => {
                                    setEditingQuotaUserId(u.id);
                                    if (u.quotaBytes == null) {
                                      setQuotaMode('default');
                                      setQuotaValue('1');
                                      setQuotaUnit('GB');
                                    } else if (u.quotaBytes === 0) {
                                      setQuotaMode('unlimited');
                                      setQuotaValue('1');
                                      setQuotaUnit('GB');
                                    } else {
                                      setQuotaMode('custom');
                                      const gb = u.quotaBytes / (1024 * 1024 * 1024);
                                      if (gb >= 1 && Number.isInteger(Math.round(gb * 10) / 10)) {
                                        setQuotaValue(String(Math.round(gb * 10) / 10));
                                        setQuotaUnit('GB');
                                      } else {
                                        setQuotaValue(String(Math.max(1, Math.round(u.quotaBytes / (1024 * 1024)))));
                                        setQuotaUnit('MB');
                                      }
                                    }
                                  }}
                                  className="text-left group min-w-[130px] rounded px-1.5 py-1 border border-transparent hover:border-zinc-200 dark:hover:border-zinc-700 hover:bg-zinc-50 dark:hover:bg-zinc-800/60 transition-colors"
                                  title="Click to edit storage quota"
                                >
                                  <div className="flex items-center justify-between gap-2 text-[11px] font-medium tabular-nums">
                                    <span>{formatBytes(used)}</span>
                                    <span className="text-zinc-400">
                                      {eff ? `/ ${formatBytes(eff)}` : 'Unlimited'}
                                    </span>
                                  </div>
                                  {eff && (
                                    <div className="h-1 w-full rounded-full bg-zinc-200 dark:bg-zinc-800 overflow-hidden mt-1">
                                      <div className={`h-full rounded-full ${barColor}`} style={{ width: `${pct}%` }} />
                                    </div>
                                  )}
                                </button>
                              );
                            })()}
                          </td>
                          <td className="py-2.5 px-3">
                            <select
                              disabled={isSelf}
                              value={u.role}
                              onChange={(e) =>
                                handleUpdateUser(u.id, { role: e.target.value as 'admin' | 'user' })
                              }
                              className="h-7 px-2 rounded border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-900 disabled:opacity-60"
                            >
                              <option value="user">user</option>
                              <option value="admin">admin</option>
                            </select>
                          </td>
                          <td className="py-2.5 px-3">
                            <button
                              disabled={isSelf}
                              onClick={() => handleUpdateUser(u.id, { disabled: !u.disabled })}
                              className={`px-2 py-0.5 rounded font-medium disabled:opacity-60 ${
                                u.disabled
                                  ? 'bg-red-100 text-red-700 dark:bg-red-950/50 dark:text-red-300'
                                  : 'bg-emerald-100 text-emerald-700 dark:bg-emerald-950/50 dark:text-emerald-300'
                              }`}
                            >
                              {u.disabled ? 'Disabled' : 'Active'}
                            </button>
                          </td>
                          <td className="py-2.5 px-3 text-right whitespace-nowrap">
                            <div className="inline-flex items-center gap-1">
                              {u.authProvider === 'local' && (
                                <button
                                  onClick={() => {
                                    const pw = window.prompt(
                                      `Enter new password for "${u.username}" (min 8 chars):`
                                    );
                                    if (pw && pw.length >= 8) {
                                      handleUpdateUser(u.id, { newPassword: pw });
                                    }
                                  }}
                                  className="p-1.5 rounded hover:bg-zinc-100 dark:hover:bg-zinc-800 text-zinc-500"
                                  title="Reset password"
                                >
                                  <KeyRound className="w-3.5 h-3.5" />
                                </button>
                              )}
                              {!isSelf && (
                                <button
                                  onClick={() => handleDeleteUser(u)}
                                  className="p-1.5 rounded hover:bg-red-50 dark:hover:bg-red-950/30 text-red-500"
                                  title="Delete user"
                                >
                                  <Trash2 className="w-3.5 h-3.5" />
                                </button>
                              )}
                            </div>
                          </td>
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
              </div>
            </div>
          ) : tab === 'sessions' ? (
            <div className="space-y-3">
              <div className="flex items-center justify-between gap-2">
                <p className="text-xs text-zinc-500 dark:text-zinc-400">
                  Active authenticated sessions across all users. Revoking a session signs that device out immediately.
                </p>
                <button
                  type="button"
                  onClick={() => void loadSessions()}
                  className="h-8 px-2.5 rounded-lg border border-zinc-300 dark:border-zinc-700 hover:bg-zinc-100 dark:hover:bg-zinc-800 text-xs font-medium flex items-center gap-1.5 shrink-0"
                >
                  <RefreshCw className={`w-3.5 h-3.5 ${loadingSessions ? 'animate-spin' : ''}`} />
                  Refresh
                </button>
              </div>

              <div className="overflow-x-auto rounded-xl border border-zinc-200 dark:border-zinc-800">
                <table className="w-full text-xs">
                  <thead className="bg-zinc-50 dark:bg-zinc-950/50 border-b border-zinc-200 dark:border-zinc-800 text-zinc-500">
                    <tr className="text-left">
                      <th className="py-2.5 px-3">User</th>
                      <th className="py-2.5 px-3">IP</th>
                      <th className="py-2.5 px-3">Device / Browser</th>
                      <th className="py-2.5 px-3">Last Active</th>
                      <th className="py-2.5 px-3">Expires</th>
                      <th className="py-2.5 px-3 text-right">Action</th>
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-zinc-100 dark:divide-zinc-800">
                    {sessions.length === 0 ? (
                      <tr>
                        <td colSpan={6} className="py-8 text-center text-zinc-500">
                          {loadingSessions ? 'Loading sessions...' : 'No active sessions found.'}
                        </td>
                      </tr>
                    ) : (
                      sessions.map((s) => (
                        <tr key={s.id}>
                          <td className="py-2.5 px-3 whitespace-nowrap">
                            <div className="font-medium text-zinc-900 dark:text-zinc-100">
                              {s.displayName}{' '}
                              {s.isCurrent && (
                                <span className="text-[10px] px-1.5 py-0.5 rounded bg-blue-100 text-blue-700 dark:bg-blue-950 dark:text-blue-300">
                                  current
                                </span>
                              )}
                            </div>
                            <div className="text-[11px] text-zinc-500">
                              {s.username} · {s.role}
                            </div>
                          </td>
                          <td className="py-2.5 px-3 font-mono text-zinc-600 dark:text-zinc-400 whitespace-nowrap">
                            {s.ipAddress || '—'}
                          </td>
                          <td
                            className="py-2.5 px-3 text-zinc-600 dark:text-zinc-400 max-w-[220px] truncate"
                            title={s.userAgent}
                          >
                            {s.userAgent || '—'}
                          </td>
                          <td className="py-2.5 px-3 text-zinc-500 whitespace-nowrap">
                            {formatDate(s.lastSeenAt || s.createdAt)}
                          </td>
                          <td className="py-2.5 px-3 text-zinc-500 whitespace-nowrap">
                            {formatDate(s.expiresAt)}
                          </td>
                          <td className="py-2.5 px-3 text-right whitespace-nowrap">
                            <button
                              type="button"
                              disabled={s.isCurrent}
                              onClick={() => void handleRevokeSession(s.id)}
                              className="h-7 px-2.5 rounded-md text-[11px] font-medium border border-red-300 dark:border-red-900 text-red-600 dark:text-red-400 hover:bg-red-50 dark:hover:bg-red-950/30 disabled:opacity-40 disabled:cursor-not-allowed"
                            >
                              Revoke
                            </button>
                          </td>
                        </tr>
                      ))
                    )}
                  </tbody>
                </table>
              </div>
            </div>
          ) : tab === 'audit' ? (
            <div className="space-y-3">
              <div className="flex items-center gap-2 flex-wrap">
                <select
                  value={auditAction}
                  onChange={(e) => {
                    const next = e.target.value;
                    setAuditAction(next);
                    void loadAuditLogs(next, auditQuery);
                  }}
                  aria-label="Filter audit action"
                  className="h-8 px-2.5 text-xs rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950"
                >
                  <option value="all">All actions</option>
                  <option value="auth.">Auth (auth.*)</option>
                  <option value="admin.">Admin (admin.*)</option>
                  <option value="share.">Shares (share.*)</option>
                  <option value="files.">Files (files.*)</option>
                  <option value="trash.">Trash (trash.*)</option>
                </select>
                <input
                  type="text"
                  value={auditQuery}
                  onChange={(e) => setAuditQuery(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') void loadAuditLogs(auditAction, auditQuery);
                  }}
                  placeholder="Search actor, target, or detail..."
                  className="h-8 px-2.5 text-xs flex-1 min-w-[180px] rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950"
                />
                <button
                  type="button"
                  onClick={() => void loadAuditLogs(auditAction, auditQuery)}
                  className="h-8 px-2.5 rounded-lg border border-zinc-300 dark:border-zinc-700 hover:bg-zinc-100 dark:hover:bg-zinc-800 text-xs font-medium flex items-center gap-1.5 shrink-0"
                >
                  <RefreshCw className={`w-3.5 h-3.5 ${loadingAudit ? 'animate-spin' : ''}`} />
                  Refresh
                </button>
              </div>

              <div className="overflow-x-auto rounded-xl border border-zinc-200 dark:border-zinc-800">
                <table className="w-full text-xs">
                  <thead className="bg-zinc-50 dark:bg-zinc-950/50 border-b border-zinc-200 dark:border-zinc-800 text-zinc-500">
                    <tr className="text-left">
                      <th className="py-2.5 px-3">Time</th>
                      <th className="py-2.5 px-3">Actor</th>
                      <th className="py-2.5 px-3">Action</th>
                      <th className="py-2.5 px-3">Target</th>
                      <th className="py-2.5 px-3">Detail</th>
                      <th className="py-2.5 px-3">IP</th>
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-zinc-100 dark:divide-zinc-800">
                    {auditLogs.length === 0 ? (
                      <tr>
                        <td colSpan={6} className="py-8 text-center text-zinc-500">
                          {loadingAudit ? 'Loading audit logs...' : 'No matching audit events.'}
                        </td>
                      </tr>
                    ) : (
                      auditLogs.map((l) => (
                        <tr key={l.id}>
                          <td className="py-2 px-3 text-zinc-500 whitespace-nowrap">
                            {formatDate(l.createdAt)}
                          </td>
                          <td className="py-2 px-3 font-medium whitespace-nowrap">
                            {l.actorUsername}
                          </td>
                          <td className="py-2 px-3 whitespace-nowrap">
                            <span className="px-1.5 py-0.5 rounded font-mono text-[10px] bg-zinc-100 dark:bg-zinc-800 text-zinc-700 dark:text-zinc-300">
                              {l.action}
                            </span>
                          </td>
                          <td className="py-2 px-3 font-mono text-zinc-600 dark:text-zinc-400 max-w-[160px] truncate" title={l.target}>
                            {l.target || '—'}
                          </td>
                          <td className="py-2 px-3 text-zinc-600 dark:text-zinc-400 max-w-[220px] truncate" title={l.detail}>
                            {l.detail || '—'}
                          </td>
                          <td className="py-2 px-3 font-mono text-zinc-500 whitespace-nowrap">
                            {l.ipAddress || '—'}
                          </td>
                        </tr>
                      ))
                    )}
                  </tbody>
                </table>
              </div>
            </div>
          ) : (
            <form onSubmit={handleSaveSettings} className="max-w-lg space-y-4">
              <label className="block">
                <span className="text-xs font-medium text-zinc-600 dark:text-zinc-400">
                  Application Name
                </span>
                <input
                  type="text"
                  required
                  value={settings.appName}
                  onChange={(e) => setSettings({ ...settings, appName: e.target.value })}
                  className="mt-1 w-full h-9 px-3 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950"
                />
              </label>

              <label className="block">
                <span className="text-xs font-medium text-zinc-600 dark:text-zinc-400">
                  Public Base URL (optional)
                </span>
                <input
                  type="url"
                  placeholder="https://drive.example.com (leave blank to auto-detect from proxy headers)"
                  value={settings.appBaseUrl}
                  onChange={(e) => setSettings({ ...settings, appBaseUrl: e.target.value })}
                  className="mt-1 w-full h-9 px-3 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950"
                />
              </label>

              <label className="flex items-start gap-2.5 p-3 rounded-xl border border-zinc-200 dark:border-zinc-800 cursor-pointer">
                <input
                  type="checkbox"
                  checked={settings.localAuthEnabled}
                  onChange={(e) =>
                    setSettings({ ...settings, localAuthEnabled: e.target.checked })
                  }
                  className="mt-0.5 accent-blue-600"
                />
                <div>
                  <div className="text-sm font-medium">Allow Local Password Login</div>
                  <div className="text-xs text-zinc-500">
                    Keep enabled as a fallback admin login alongside OIDC / LDAP.
                  </div>
                </div>
              </label>

              <label className="flex items-start gap-2.5 p-3 rounded-xl border border-zinc-200 dark:border-zinc-800 cursor-pointer">
                <input
                  type="checkbox"
                  checked={settings.allowPublicShares}
                  onChange={(e) =>
                    setSettings({ ...settings, allowPublicShares: e.target.checked })
                  }
                  className="mt-0.5 accent-blue-600"
                />
                <div>
                  <div className="text-sm font-medium">Allow Public Share Links (/s/...)</div>
                  <div className="text-xs text-zinc-500">
                    When disabled, users can still share items internally with other users in Ferrodrive.
                  </div>
                </div>
              </label>

              <label className="block">
                <span className="text-xs font-medium text-zinc-600 dark:text-zinc-400">
                  Trash Retention (days)
                </span>
                <input
                  type="number"
                  min={1}
                  max={365}
                  value={settings.trashRetentionDays ?? 30}
                  onChange={(e) =>
                    setSettings({
                      ...settings,
                      trashRetentionDays: Math.max(1, Math.min(365, Number(e.target.value) || 30)),
                    })
                  }
                  className="mt-1 w-32 h-9 px-3 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950"
                />
                <p className="text-[11px] text-zinc-500 mt-1">
                  Items moved to Trash are automatically deleted after this many days (1–365).
                </p>
              </label>

              <div>
                <span className="text-xs font-medium text-zinc-600 dark:text-zinc-400">
                  Default User Storage Quota (optional)
                </span>
                <div className="mt-1 flex items-center gap-2">
                  <input
                    type="number"
                    min={1}
                    placeholder="Unlimited"
                    value={defaultQuotaValue}
                    onChange={(e) => setDefaultQuotaValue(e.target.value)}
                    className="w-36 h-9 px-3 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950"
                  />
                  <select
                    value={defaultQuotaUnit}
                    onChange={(e) => setDefaultQuotaUnit(e.target.value as 'MB' | 'GB')}
                    className="h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950"
                  >
                    <option value="MB">MB</option>
                    <option value="GB">GB</option>
                  </select>
                </div>
                <p className="text-[11px] text-zinc-500 mt-1">
                  Applies to all users without a custom per-user quota. Leave blank for unlimited.
                </p>
              </div>

              <button
                type="submit"
                disabled={savingSettings}
                className="h-9 px-4 rounded-lg bg-blue-600 hover:bg-blue-700 disabled:opacity-60 text-white text-sm font-medium flex items-center gap-1.5"
              >
                {savingSettings ? (
                  <Loader2 className="w-4 h-4 animate-spin" />
                ) : (
                  <CheckCircle2 className="w-4 h-4" />
                )}
                Save System Settings
              </button>
            </form>
          )}
        </div>
      </div>
    </div>
  );
}
