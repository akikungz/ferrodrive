export type ThemeMode = 'system' | 'light' | 'dark';
export type ViewMode = 'list' | 'grid';
export type SortField = 'name' | 'size' | 'modified';
export type SortOrder = 'asc' | 'desc';

export type FileCategory =
  | 'folder'
  | 'image'
  | 'video'
  | 'audio'
  | 'pdf'
  | 'text'
  | 'archive'
  | 'other';

export interface UserPreferences {
  theme: ThemeMode;
  viewMode: ViewMode;
}

export interface UserProfile {
  id: string;
  username: string;
  email: string | null;
  displayName: string;
  authProvider: 'local' | 'oidc';
  preferences: UserPreferences;
}

export interface AuthMode {
  oidcEnabled: boolean;
  localEnabled: boolean;
  userIsolationMode: 'per_user' | 'shared';
}

export interface AuthMeResponse {
  authenticated: boolean;
  user?: UserProfile;
  mode: AuthMode;
}

export interface BreadcrumbItem {
  name: string;
  path: string;
}

export interface FileItem {
  name: string;
  path: string;
  isDir: boolean;
  size: number;
  modifiedAt: string;
  mimeType: string;
  extension: string;
  category: FileCategory;
}

export interface StorageInfo {
  totalBytes: number;
  freeBytes: number;
}

export interface ListFilesResponse {
  path: string;
  breadcrumbs: BreadcrumbItem[];
  items: FileItem[];
  storage: StorageInfo;
}

export interface FolderEntry {
  name: string;
  path: string;
}

export interface ListFoldersResponse {
  path: string;
  parent: string | null;
  folders: FolderEntry[];
}

export interface ShareItem {
  id: string;
  token: string;
  url: string;
  filePath: string;
  name: string;
  isDir: boolean;
  hasPassword: boolean;
  expiresAt: string | null;
  maxDownloads: number | null;
  downloadCount: number;
  createdAt: string;
}

export interface PublicShareResponse {
  token: string;
  name: string;
  isDir: boolean;
  requiresPassword: boolean;
  mimeType?: string;
  extension?: string;
  category?: FileCategory;
  size?: number;
  modifiedAt?: string;
  expiresAt?: string | null;
  maxDownloads?: number | null;
  downloadCount?: number;
  subpath?: string;
  breadcrumbs?: BreadcrumbItem[];
  items?: FileItem[];
}

export interface UploadTask {
  id: string;
  uploadId?: string;
  file: File;
  targetDir: string;
  relativePath?: string;
  displayName: string;
  status: 'queued' | 'uploading' | 'assembling' | 'done' | 'error' | 'cancelled';
  loadedBytes: number;
  totalBytes: number;
  progress: number;
  error?: string;
  abortController: AbortController;
}

export interface ToastMessage {
  id: string;
  type: 'success' | 'error' | 'info';
  message: string;
}
