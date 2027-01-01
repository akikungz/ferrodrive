import type {
  ActiveSessionDto,
  AdminUserDto,
  AppPasswordDto,
  AuditLogEntryDto,
  AuthMeResponse,
  AuthProvidersResponse,
  ConflictEntry,
  ConflictStrategy,
  CreatedAppPasswordDto,
  DirectoryUserDto,
  DuplicatesResponse,
  FileDetailsDto,
  FileGrantDto,
  IdentityProviderDto,
  ListFilesResponse,
  ListFoldersResponse,
  ListTrashResponse,
  FileItem,
  PublicShareResponse,
  RuntimeSettingsDto,
  SearchFilesResponse,
  ShareItem,
  SortField,
  SortOrder,
  StorageMapResponse,
  UserPreferences,
  UserSessionDto,
} from './types';

export const CHUNK_SIZE = 5 * 1024 * 1024; // 5 MB chunks

export class ApiError extends Error {
  status: number;
  constructor(status: number, message: string) {
    super(message);
    this.name = 'ApiError';
    this.status = status;
  }
}

async function request<T>(url: string, init: RequestInit = {}): Promise<T> {
  const headers = new Headers(init.headers);
  headers.set('X-Requested-With', 'XMLHttpRequest');
  if (init.body && typeof init.body === 'string' && !headers.has('Content-Type')) {
    headers.set('Content-Type', 'application/json');
  }

  const res = await fetch(url, {
    ...init,
    headers,
    credentials: 'include',
  });

  if (!res.ok) {
    let msg = `Request failed (${res.status})`;
    try {
      const data = await res.json();
      if (data && typeof data.error === 'string') {
        msg = data.error;
      } else if (data && typeof data.message === 'string') {
        msg = data.message;
      }
    } catch {
      // ignore json parse error
    }
    throw new ApiError(res.status, msg);
  }

  if (res.status === 204) {
    return undefined as T;
  }

  const ct = res.headers.get('content-type') || '';
  if (ct.includes('application/json')) {
    return (await res.json()) as T;
  }
  return (await res.text()) as unknown as T;
}

export const api = {
  async me(): Promise<AuthMeResponse> {
    const res = await fetch('/api/auth/me', {
      credentials: 'include',
      headers: { 'X-Requested-With': 'XMLHttpRequest' },
    });
    if (res.status !== 200 && res.status !== 401) {
      let msg = `Authentication check failed (${res.status})`;
      try {
        const errData = (await res.json()) as { error?: string; message?: string };
        if (errData?.error) msg = errData.error;
        else if (errData?.message) msg = errData.message;
      } catch {
        // ignore json parse error
      }
      throw new ApiError(res.status, msg);
    }
    const data = (await res.json()) as AuthMeResponse;
    if (!data || typeof data !== 'object' || !data.mode || typeof data.mode !== 'object') {
      throw new ApiError(res.status, 'Malformed authentication response');
    }
    return data;
  },

  getAuthProviders(): Promise<AuthProvidersResponse> {
    return request('/api/auth/providers');
  },

  passwordLogin(providerId: string, username: string, password: string): Promise<AuthMeResponse> {
    return request('/api/auth/password/login', {
      method: 'POST',
      body: JSON.stringify({ providerId, username, password }),
    });
  },

  changeLocalPassword(currentPassword: string, newPassword: string): Promise<{ ok: boolean }> {
    return request('/api/auth/local/password', {
      method: 'POST',
      body: JSON.stringify({ currentPassword, newPassword }),
    });
  },

  listAppPasswords(): Promise<{ appPasswords: AppPasswordDto[] }> {
    return request('/api/auth/app-passwords');
  },

  createAppPassword(label: string): Promise<CreatedAppPasswordDto> {
    return request('/api/auth/app-passwords', {
      method: 'POST',
      body: JSON.stringify({ label }),
    });
  },

  deleteAppPassword(id: string): Promise<{ ok: boolean }> {
    return request(`/api/auth/app-passwords/${encodeURIComponent(id)}`, {
      method: 'DELETE',
    });
  },

  listMySessions(): Promise<{ sessions: UserSessionDto[] }> {
    return request('/api/auth/sessions');
  },

  revokeMySession(id: string): Promise<{ ok: boolean }> {
    return request(`/api/auth/sessions/${encodeURIComponent(id)}`, {
      method: 'DELETE',
    });
  },

  revokeOtherMySessions(): Promise<{ ok: boolean; revoked: number }> {
    return request('/api/auth/sessions', { method: 'DELETE' });
  },

  logout(): Promise<{ ok: boolean }> {
    return request('/api/auth/logout', { method: 'POST' });
  },

  updatePreferences(prefs: Partial<UserPreferences>): Promise<{ preferences: UserPreferences }> {
    return request('/api/auth/preferences', {
      method: 'PUT',
      body: JSON.stringify(prefs),
    });
  },

  // --- Admin Settings, IdP & Users ---
  getAdminSettings(): Promise<RuntimeSettingsDto> {
    return request('/api/admin/settings');
  },

  updateAdminSettings(settings: RuntimeSettingsDto): Promise<RuntimeSettingsDto> {
    return request('/api/admin/settings', {
      method: 'PUT',
      body: JSON.stringify(settings),
    });
  },

  listAdminIdps(): Promise<{ providers: IdentityProviderDto[] }> {
    return request('/api/admin/idp');
  },

  createAdminIdp(payload: {
    id?: string;
    name: string;
    kind: 'oidc' | 'ldap';
    enabled: boolean;
    priority: number;
    config: Record<string, any>;
    secret?: string;
  }): Promise<IdentityProviderDto> {
    return request('/api/admin/idp', {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  },

  updateAdminIdp(
    id: string,
    payload: {
      name: string;
      kind: 'oidc' | 'ldap';
      enabled: boolean;
      priority: number;
      config: Record<string, any>;
      secret?: string;
      clearSecret?: boolean;
    }
  ): Promise<IdentityProviderDto> {
    return request(`/api/admin/idp/${encodeURIComponent(id)}`, {
      method: 'PUT',
      body: JSON.stringify(payload),
    });
  },

  deleteAdminIdp(id: string): Promise<{ ok: boolean }> {
    return request(`/api/admin/idp/${encodeURIComponent(id)}`, { method: 'DELETE' });
  },

  testAdminIdp(payload: {
    id?: string;
    kind: 'oidc' | 'ldap';
    config: Record<string, any>;
    secret?: string;
  }): Promise<{ ok: boolean; message: string }> {
    return request('/api/admin/idp/test', {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  },

  listAdminUsers(): Promise<{ users: AdminUserDto[] }> {
    return request('/api/admin/users');
  },

  createLocalUser(payload: {
    username: string;
    password: string;
    displayName?: string;
    email?: string;
    role: 'user' | 'admin';
    quotaBytes?: number | null;
  }): Promise<AdminUserDto> {
    return request('/api/admin/users', {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  },

  updateAdminUser(
    id: string,
    payload: {
      role?: 'admin' | 'user';
      disabled?: boolean;
      newPassword?: string;
      revokeAppPasswords?: boolean;
      quotaBytes?: number | null;
      clearQuota?: boolean;
    }
  ): Promise<AdminUserDto> {
    return request(`/api/admin/users/${encodeURIComponent(id)}`, {
      method: 'PUT',
      body: JSON.stringify(payload),
    });
  },

  deleteAdminUser(id: string, opts?: { deleteFiles?: boolean }): Promise<{ ok: boolean }> {
    const qs = opts?.deleteFiles ? '?deleteFiles=true' : '';
    return request(`/api/admin/users/${encodeURIComponent(id)}${qs}`, { method: 'DELETE' });
  },

  listAdminSessions(): Promise<{ sessions: ActiveSessionDto[] }> {
    return request('/api/admin/sessions');
  },

  revokeAdminSession(id: string): Promise<{ ok: boolean }> {
    return request(`/api/admin/sessions/${encodeURIComponent(id)}`, { method: 'DELETE' });
  },

  listAdminAuditLogs(params: {
    limit?: number;
    action?: string;
    q?: string;
  } = {}): Promise<{ logs: AuditLogEntryDto[] }> {
    const qs = new URLSearchParams();
    if (params.limit) qs.set('limit', String(params.limit));
    if (params.action && params.action !== 'all') qs.set('action', params.action);
    if (params.q && params.q.trim()) qs.set('q', params.q.trim());
    const q = qs.toString();
    return request(`/api/admin/audit-logs${q ? `?${q}` : ''}`);
  },

  async downloadAdminBackup(): Promise<void> {
    const res = await fetch('/api/admin/backup', {
      credentials: 'include',
      headers: { 'X-Requested-With': 'XMLHttpRequest' },
    });
    if (!res.ok) {
      let msg = `Backup download failed (${res.status})`;
      try {
        const data = await res.json();
        if (data?.error) msg = data.error;
      } catch {
        // ignore
      }
      throw new ApiError(res.status, msg);
    }
    const cd = res.headers.get('content-disposition') || '';
    const match = cd.match(/filename="([^"]+)"/);
    const filename = match ? match[1] : `ferrodrive-backup-${Date.now()}.db`;
    const blob = await res.blob();
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = filename;
    document.body.appendChild(a);
    a.click();
    a.remove();
    window.setTimeout(() => URL.revokeObjectURL(url), 1000);
  },

  // --- Files ---
  listFiles(
    path: string,
    sort: SortField = 'name',
    order: SortOrder = 'asc',
    search = '',
    signal?: AbortSignal
  ): Promise<ListFilesResponse> {
    const qs = new URLSearchParams({ path, sort, order });
    if (search.trim()) qs.set('search', search.trim());
    return request(`/api/files?${qs.toString()}`, { signal });
  },

  searchFiles(
    q: string,
    path = '/',
    limit = 100,
    content = false,
    signal?: AbortSignal
  ): Promise<SearchFilesResponse> {
    const qs = new URLSearchParams({ q: q.trim(), path, limit: String(limit) });
    if (content) qs.set('content', 'true');
    return request(`/api/files/search?${qs.toString()}`, { signal });
  },

  listRecentFiles(limit = 50, signal?: AbortSignal): Promise<ListFilesResponse> {
    const qs = new URLSearchParams({ limit: String(limit) });
    return request(`/api/files/recent?${qs.toString()}`, { signal });
  },

  listStarredFiles(signal?: AbortSignal): Promise<ListFilesResponse> {
    return request('/api/files/starred', { signal });
  },

  starFile(path: string): Promise<{ ok: boolean; path: string; starred: boolean }> {
    return request('/api/files/star', {
      method: 'POST',
      body: JSON.stringify({ path }),
    });
  },

  unstarFile(path: string): Promise<{ ok: boolean; path: string; starred: boolean }> {
    return request('/api/files/star', {
      method: 'DELETE',
      body: JSON.stringify({ path }),
    });
  },

  saveFileContent(
    path: string,
    content: string
  ): Promise<{ ok: boolean; path: string; size: number; modifiedAt: string }> {
    return request('/api/files/content', {
      method: 'PUT',
      body: JSON.stringify({ path, content }),
    });
  },

  listFolders(path: string): Promise<ListFoldersResponse> {
    const qs = new URLSearchParams({ path });
    return request(`/api/files/folders?${qs.toString()}`);
  },

  mkdir(path: string, name: string): Promise<{ path: string }> {
    return request('/api/files/mkdir', {
      method: 'POST',
      body: JSON.stringify({ path, name }),
    });
  },

  createFile(path: string, name: string, content = ''): Promise<FileItem> {
    return request('/api/files/create', {
      method: 'POST',
      body: JSON.stringify({ path, name, content }),
    });
  },

  rename(path: string, newName: string): Promise<{ path: string }> {
    return request('/api/files/rename', {
      method: 'POST',
      body: JSON.stringify({ path, newName }),
    });
  },

  checkConflicts(destination: string, names: string[]): Promise<{ conflicts: ConflictEntry[] }> {
    return request('/api/files/check-conflicts', {
      method: 'POST',
      body: JSON.stringify({ destination, names }),
    });
  },

  move(
    sources: string[],
    destination: string,
    conflict?: ConflictStrategy
  ): Promise<{ moved: number; skipped?: number }> {
    return request('/api/files/move', {
      method: 'POST',
      body: JSON.stringify({ sources, destination, conflict }),
    });
  },

  copy(
    sources: string[],
    destination: string,
    conflict?: ConflictStrategy
  ): Promise<{ copied: number; skipped?: number }> {
    return request('/api/files/copy', {
      method: 'POST',
      body: JSON.stringify({ sources, destination, conflict }),
    });
  },

  deleteFiles(paths: string[], permanent = false): Promise<{ deleted: number; trashed?: boolean }> {
    return request('/api/files', {
      method: 'DELETE',
      body: JSON.stringify({ paths, permanent }),
    });
  },

  // --- Trash / Recycle Bin ---
  listTrash(signal?: AbortSignal): Promise<ListTrashResponse> {
    return request('/api/trash', { signal });
  },

  restoreTrash(ids: string[]): Promise<{ restored: number; items: Array<{ id: string; restoredPath: string }> }> {
    return request('/api/trash/restore', {
      method: 'POST',
      body: JSON.stringify({ ids }),
    });
  },

  deleteTrashPermanently(ids: string[]): Promise<{ deleted: number }> {
    return request('/api/trash', {
      method: 'DELETE',
      body: JSON.stringify({ ids }),
    });
  },

  emptyTrash(): Promise<{ deleted: number }> {
    return request('/api/trash/empty', {
      method: 'POST',
    });
  },

  downloadUrl(path: string): string {
    return `/api/files/download?path=${encodeURIComponent(path)}`;
  },

  previewUrl(path: string): string {
    return `/api/files/preview?path=${encodeURIComponent(path)}`;
  },

  thumbnailUrl(path: string, size = 400): string {
    return `/api/files/thumbnail?path=${encodeURIComponent(path)}&size=${size}`;
  },

  getStorageMap(path = '/', depth = 3, signal?: AbortSignal): Promise<StorageMapResponse> {
    const qs = new URLSearchParams({ path, depth: String(depth) });
    return request(`/api/files/storage-map?${qs.toString()}`, { signal });
  },

  getDuplicates(): Promise<DuplicatesResponse> {
    return request('/api/files/duplicates');
  },

  getFileDetails(path: string, checksum = false): Promise<FileDetailsDto> {
    const qs = new URLSearchParams({ path });
    if (checksum) qs.set('checksum', 'true');
    return request(`/api/files/details?${qs.toString()}`);
  },

  async fetchPreviewText(path: string): Promise<string> {
    const res = await fetch(api.previewUrl(path), {
      credentials: 'include',
      headers: { 'X-Requested-With': 'XMLHttpRequest' },
    });
    if (!res.ok) throw new ApiError(res.status, 'Failed to load file preview');
    return res.text();
  },

  async downloadZip(paths: string[]): Promise<void> {
    const res = await fetch('/api/files/zip', {
      method: 'POST',
      credentials: 'include',
      headers: {
        'Content-Type': 'application/json',
        'X-Requested-With': 'XMLHttpRequest',
      },
      body: JSON.stringify({ paths }),
    });
    if (!res.ok) {
      let msg = `Download failed (${res.status})`;
      try {
        const data = await res.json();
        if (data?.error) msg = data.error;
      } catch {
        // ignore
      }
      throw new ApiError(res.status, msg);
    }
    const blob = await res.blob();
    const disposition = res.headers.get('content-disposition') || '';
    const match = disposition.match(/filename="?([^";]+)"?/i);
    const filename = match ? match[1] : 'ferrodrive-download.zip';
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = filename;
    document.body.appendChild(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  },

  // --- Chunked Uploads ---
  initUpload(
    payload: {
      targetDir: string;
      filename: string;
      relativePath?: string;
      totalSize: number;
      totalChunks: number;
      conflict?: ConflictStrategy;
    },
    signal?: AbortSignal
  ): Promise<{ uploadId: string; receivedChunks: number[] }> {
    return request('/api/uploads/init', {
      method: 'POST',
      body: JSON.stringify(payload),
      signal,
    });
  },

  async uploadChunk(
    uploadId: string,
    index: number,
    chunk: Blob,
    signal: AbortSignal
  ): Promise<void> {
    const res = await fetch(`/api/uploads/${encodeURIComponent(uploadId)}/chunk/${index}`, {
      method: 'PUT',
      credentials: 'include',
      headers: {
        'X-Requested-With': 'XMLHttpRequest',
        'Content-Type': 'application/octet-stream',
      },
      body: chunk,
      signal,
    });
    if (!res.ok) {
      let msg = `Chunk ${index} failed (${res.status})`;
      try {
        const data = await res.json();
        if (data?.error) msg = data.error;
      } catch {
        // ignore
      }
      throw new ApiError(res.status, msg);
    }
  },

  completeUpload(
    uploadId: string,
    signal?: AbortSignal
  ): Promise<{ path: string; size: number; skipped?: boolean }> {
    return request(`/api/uploads/${encodeURIComponent(uploadId)}/complete`, {
      method: 'POST',
      signal,
    });
  },

  cancelUpload(uploadId: string): Promise<{ ok: boolean }> {
    return request(`/api/uploads/${encodeURIComponent(uploadId)}`, {
      method: 'DELETE',
    });
  },

  // --- Internal User-to-User Grants ---
  searchDirectoryUsers(q = ''): Promise<{ users: DirectoryUserDto[] }> {
    const qs = q.trim() ? `?q=${encodeURIComponent(q.trim())}` : '';
    return request(`/api/users/directory${qs}`);
  },

  listGrants(path?: string): Promise<{ grants: FileGrantDto[] }> {
    const qs = path ? `?path=${encodeURIComponent(path)}` : '';
    return request(`/api/grants${qs}`);
  },

  upsertGrant(payload: {
    path: string;
    granteeUserId: string;
    permission: 'viewer' | 'editor';
  }): Promise<FileGrantDto> {
    return request('/api/grants', {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  },

  deleteGrant(id: string): Promise<{ ok: boolean }> {
    return request(`/api/grants/${encodeURIComponent(id)}`, {
      method: 'DELETE',
    });
  },

  // --- Public Share Links ---
  listShares(path?: string): Promise<{ shares: ShareItem[] }> {
    const qs = path ? `?path=${encodeURIComponent(path)}` : '';
    return request(`/api/shares${qs}`);
  },

  createShare(payload: {
    path: string;
    expiresAt?: string | null;
    password?: string | null;
    maxDownloads?: number | null;
    mode?: 'download' | 'upload';
  }): Promise<ShareItem> {
    return request('/api/shares', {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  },

  deleteShare(id: string): Promise<{ ok: boolean }> {
    return request(`/api/shares/${encodeURIComponent(id)}`, {
      method: 'DELETE',
    });
  },

  getPublicShare(token: string, subpath = '/'): Promise<PublicShareResponse> {
    const qs = subpath && subpath !== '/' ? `?subpath=${encodeURIComponent(subpath)}` : '';
    return request(`/api/public/s/${encodeURIComponent(token)}${qs}`);
  },

  verifyPublicShare(token: string, password: string): Promise<{ ok: boolean }> {
    return request(`/api/public/s/${encodeURIComponent(token)}/verify`, {
      method: 'POST',
      body: JSON.stringify({ password }),
    });
  },

  publicShareDownloadUrl(token: string, subpath = '/', inline = false): string {
    const qs = new URLSearchParams();
    if (subpath && subpath !== '/') qs.set('subpath', subpath);
    if (inline) qs.set('inline', '1');
    const q = qs.toString();
    return `/api/public/s/${encodeURIComponent(token)}/download${q ? `?${q}` : ''}`;
  },

  async fetchPublicPreviewText(token: string, subpath = '/'): Promise<string> {
    const res = await fetch(api.publicShareDownloadUrl(token, subpath, true), {
      credentials: 'include',
      headers: { 'X-Requested-With': 'XMLHttpRequest' },
    });
    if (!res.ok) throw new ApiError(res.status, 'Failed to load preview');
    return res.text();
  },

  async publicFileDropUpload(params: {
    token: string;
    file: File;
    signal?: AbortSignal;
    onProgress?: (loadedBytes: number, totalBytes: number) => void;
  }): Promise<{ name: string; size: number }> {
    const { token, file, signal, onProgress } = params;
    const base = `/api/public/s/${encodeURIComponent(token)}/uploads`;
    const totalSize = file.size;
    const totalChunks = totalSize === 0 ? 1 : Math.ceil(totalSize / CHUNK_SIZE);

    const { uploadId } = await request<{ uploadId: string; receivedChunks: number[] }>(
      `${base}/init`,
      {
        method: 'POST',
        body: JSON.stringify({
          filename: file.name,
          totalSize,
          totalChunks,
        }),
        signal,
      }
    );

    let loaded = 0;
    try {
      for (let i = 0; i < totalChunks; i++) {
        const start = i * CHUNK_SIZE;
        const end = Math.min(totalSize, start + CHUNK_SIZE);
        const chunk = file.slice(start, end);
        const res = await fetch(`${base}/${encodeURIComponent(uploadId)}/chunk/${i}`, {
          method: 'PUT',
          credentials: 'include',
          headers: {
            'X-Requested-With': 'XMLHttpRequest',
            'Content-Type': 'application/octet-stream',
          },
          body: chunk,
          signal,
        });
        if (!res.ok) {
          let msg = `Chunk ${i} failed (${res.status})`;
          try {
            const errJson = await res.json();
            if (errJson?.error) msg = errJson.error;
          } catch {
            // ignore
          }
          throw new ApiError(res.status, msg);
        }
        loaded += chunk.size;
        onProgress?.(loaded, totalSize);
      }

      return await request<{ name: string; size: number }>(
        `${base}/${encodeURIComponent(uploadId)}/complete`,
        { method: 'POST', signal }
      );
    } catch (err) {
      await fetch(`${base}/${encodeURIComponent(uploadId)}`, {
        method: 'DELETE',
        credentials: 'include',
        headers: { 'X-Requested-With': 'XMLHttpRequest' },
      }).catch(() => {});
      throw err;
    }
  },
};

export async function runChunkedUpload(params: {
  file: File;
  targetDir: string;
  relativePath?: string;
  conflict?: ConflictStrategy;
  signal: AbortSignal;
  onInit?: (uploadId: string) => void;
  onProgress: (loadedBytes: number, totalBytes: number, status: 'uploading' | 'assembling') => void;
}): Promise<{ path: string; size: number; skipped?: boolean }> {
  const { file, targetDir, relativePath, conflict, signal, onInit, onProgress } = params;
  const totalSize = file.size;
  const totalChunks = totalSize === 0 ? 1 : Math.ceil(totalSize / CHUNK_SIZE);

  const { uploadId, receivedChunks } = await api.initUpload({
    targetDir,
    filename: file.name,
    relativePath,
    totalSize,
    totalChunks,
    conflict,
  }, signal);

  onInit?.(uploadId);

  const received = new Set(receivedChunks || []);
  let loaded = 0;

  for (let i = 0; i < totalChunks; i++) {
    if (signal.aborted) {
      await api.cancelUpload(uploadId).catch(() => {});
      throw new DOMException('Upload cancelled', 'AbortError');
    }

    const start = i * CHUNK_SIZE;
    const end = Math.min(start + CHUNK_SIZE, totalSize);
    const chunkBlob = totalSize === 0 ? new Blob([]) : file.slice(start, end);

    if (received.has(i)) {
      loaded += chunkBlob.size;
      onProgress(loaded, totalSize, 'uploading');
      continue;
    }

    let attempt = 0;
    while (true) {
      try {
        await api.uploadChunk(uploadId, i, chunkBlob, signal);
        break;
      } catch (err) {
        if (signal.aborted || (err instanceof DOMException && err.name === 'AbortError')) {
          await api.cancelUpload(uploadId).catch(() => {});
          throw err;
        }
        // Do not retry non-retryable client or quota errors (4xx, 507)
        if (err instanceof ApiError && ((err.status >= 400 && err.status < 500) || err.status === 507)) {
          await api.cancelUpload(uploadId).catch(() => {});
          throw err;
        }
        attempt++;
        if (attempt > 2) {
          throw err;
        }
        await new Promise((r) => setTimeout(r, 400 * attempt));
      }
    }

    loaded += chunkBlob.size;
    onProgress(loaded, totalSize, 'uploading');
  }

  onProgress(totalSize, totalSize, 'assembling');
  return api.completeUpload(uploadId, signal);
}

export function formatBytes(bytes: number): string {
  if (bytes === 0) return '0 B';
  if (bytes < 0 || !Number.isFinite(bytes)) return '—';
  const units = ['B', 'KB', 'MB', 'GB', 'TB', 'PB'];
  const i = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), units.length - 1);
  const val = bytes / Math.pow(1024, i);
  return `${val >= 100 || i === 0 ? val.toFixed(0) : val.toFixed(1)} ${units[i]}`;
}

export function formatDate(iso: string): string {
  if (!iso) return '—';
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return '—';
  const now = new Date();
  const sameYear = d.getFullYear() === now.getFullYear();
  return d.toLocaleString(undefined, {
    month: 'short',
    day: 'numeric',
    year: sameYear ? undefined : 'numeric',
    hour: '2-digit',
    minute: '2-digit',
  });
}

export function parentPath(path: string): string {
  const clean = path.replace(/\/+$/, '');
  if (!clean || clean === '/') return '/';
  const idx = clean.lastIndexOf('/');
  if (idx <= 0) return '/';
  return clean.slice(0, idx);
}
