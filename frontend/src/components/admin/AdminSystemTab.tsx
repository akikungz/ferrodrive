import { useEffect, useState } from 'react';
import { CheckCircle2, DatabaseBackup, Loader2 } from 'lucide-react';
import { api } from '../../api';
import type { RuntimeSettingsDto } from '../../types';

interface AdminSystemTabProps {
  settings: RuntimeSettingsDto;
  setSettings: React.Dispatch<React.SetStateAction<RuntimeSettingsDto>>;
  defaultQuotaValue: string;
  setDefaultQuotaValue: (v: string) => void;
  defaultQuotaUnit: 'MB' | 'GB';
  setDefaultQuotaUnit: (v: 'MB' | 'GB') => void;
  savingSettings: boolean;
  handleSaveSettings: (e: React.FormEvent) => Promise<void>;
  onNotify: (type: 'success' | 'error', msg: string) => void;
}

export function AdminSystemTab({
  settings,
  setSettings,
  defaultQuotaValue,
  setDefaultQuotaValue,
  defaultQuotaUnit,
  setDefaultQuotaUnit,
  savingSettings,
  handleSaveSettings,
  onNotify,
}: AdminSystemTabProps) {
  const [downloadingBackup, setDownloadingBackup] = useState(false);
  const [retentionDraft, setRetentionDraft] = useState(String(settings.trashRetentionDays ?? 30));

  useEffect(() => {
    setRetentionDraft(String(settings.trashRetentionDays ?? 30));
  }, [settings.trashRetentionDays]);

  const handleDownloadBackup = async () => {
    setDownloadingBackup(true);
    try {
      await api.downloadAdminBackup();
      onNotify('success', 'SQLite metadata backup downloaded');
    } catch (err: unknown) {
      const msg = err instanceof Error ? err.message : 'Backup download failed';
      onNotify('error', msg);
    } finally {
      setDownloadingBackup(false);
    }
  };

  return (
            <div className="max-w-lg space-y-6">
            <form onSubmit={handleSaveSettings} className="space-y-4">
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

              <label className="flex items-start gap-2.5 p-3 rounded-xl border border-zinc-200 dark:border-zinc-800 cursor-pointer">
                <input
                  type="checkbox"
                  checked={settings.webdavDeleteToTrash ?? true}
                  onChange={(e) =>
                    setSettings({ ...settings, webdavDeleteToTrash: e.target.checked })
                  }
                  className="mt-0.5 accent-blue-600"
                />
                <div>
                  <div className="text-sm font-medium">Move WebDAV deletes to Trash</div>
                  <div className="text-xs text-zinc-500">
                    OS metadata files (<code className="font-mono">.DS_Store</code>,{' '}
                    <code className="font-mono">._*</code>,{' '}
                    <code className="font-mono">~$*</code>) are deleted permanently.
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
                  value={retentionDraft}
                  onChange={(e) => {
                    const raw = e.target.value;
                    setRetentionDraft(raw);
                    const parsed = Number(raw);
                    if (raw.trim() !== '' && Number.isFinite(parsed)) {
                      setSettings({
                        ...settings,
                        trashRetentionDays: Math.max(1, Math.min(365, Math.round(parsed))),
                      });
                    }
                  }}
                  onBlur={() => {
                    const parsed = Number(retentionDraft);
                    const clamped =
                      retentionDraft.trim() !== '' && Number.isFinite(parsed)
                        ? Math.max(1, Math.min(365, Math.round(parsed)))
                        : 30;
                    setRetentionDraft(String(clamped));
                    setSettings({ ...settings, trashRetentionDays: clamped });
                  }}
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
                    min={0.1}
                    step="any"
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

            <div className="pt-5 border-t border-zinc-200 dark:border-zinc-800 space-y-2.5">
              <div className="text-sm font-semibold text-zinc-900 dark:text-zinc-100">
                Database Backup
              </div>
              <p className="text-xs text-zinc-500 dark:text-zinc-400">
                Download a consistent online snapshot of <code className="font-mono">app.db</code>{' '}
                using SQLite <code className="font-mono">VACUUM INTO</code> (includes settings, IdPs,
                users, quotas, shares, grants, app passwords, and audit logs). Keep the matching{' '}
                <code className="font-mono">.master.key</code> or{' '}
                <code className="font-mono">SESSION_SECRET</code> to decrypt stored IdP secrets.
              </p>
              <button
                type="button"
                disabled={downloadingBackup}
                onClick={handleDownloadBackup}
                className="h-9 px-4 rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-900 hover:bg-zinc-100 dark:hover:bg-zinc-800 disabled:opacity-60 text-sm font-medium inline-flex items-center gap-2"
              >
                {downloadingBackup ? (
                  <Loader2 className="w-4 h-4 animate-spin" />
                ) : (
                  <DatabaseBackup className="w-4 h-4 text-blue-500" />
                )}
                Download SQLite Backup
              </button>
            </div>

            {(settings.version || settings.schemaVersion !== undefined) && (
              <div className="pt-5 border-t border-zinc-200 dark:border-zinc-800 space-y-2">
                <div className="text-sm font-semibold text-zinc-900 dark:text-zinc-100">
                  System Information
                </div>
                <div
                  data-testid="system-version-info"
                  className="rounded-xl border border-zinc-200 dark:border-zinc-800 bg-zinc-50/70 dark:bg-zinc-950/50 px-4 py-3 text-xs flex flex-wrap items-center gap-x-6 gap-y-1.5 text-zinc-600 dark:text-zinc-400"
                >
                  {settings.version && (
                    <div>
                      Version:{' '}
                      <span className="font-mono font-semibold text-zinc-900 dark:text-zinc-100">
                        v{settings.version}
                      </span>
                    </div>
                  )}
                  {settings.schemaVersion !== undefined && (
                    <div>
                      SQLite Schema:{' '}
                      <span className="font-mono font-semibold text-zinc-900 dark:text-zinc-100">
                        v{settings.schemaVersion}
                      </span>
                    </div>
                  )}
                </div>
              </div>
            )}
            </div>

  );
}
