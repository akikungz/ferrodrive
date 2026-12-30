export type ThemeMode = 'system' | 'light' | 'dark';
export type ViewMode = 'list' | 'grid';
export type SortField = 'name' | 'size' | 'modified';
export type SortOrder = 'asc' | 'desc';
export type AccessPermission = 'owner' | 'editor' | 'viewer';
export type ConflictStrategy = 'fail' | 'overwrite' | 'keep_both' | 'skip';

export interface ConflictEntry {
  name: string;
  isDir: boolean;
  size: number;
  modifiedAt: string;
}
export type FileScope =
  | 'home'
  | 'shared_root'
  | 'shared_item'
  | 'starred'
  | 'recent'
  | 'search'
  | 'trash'
  | 'storage'
  | 'admin'
  | 'shares';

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
  authProvider: 'local' | 'oidc' | 'ldap';
  role?: 'admin' | 'user';
  rootFolder?: string;
  groups?: string[];
  preferences: UserPreferences;
}

export interface AuthMode {
  appName?: string;
  oidcEnabled: boolean;
  localEnabled: boolean;
  allowPublicShares?: boolean;
  userIsolationMode: 'per_user' | 'shared';
}

export interface AuthMeResponse {
  authenticated: boolean;
  user?: UserProfile;
  mode: AuthMode;
}

export interface AuthProviderOption {
  id: string;
  kind: 'oidc' | 'ldap' | 'local';
  label: string;
}

export interface AuthProvidersResponse {
  appName: string;
  passwordProviders: AuthProviderOption[];
  ssoProviders: AuthProviderOption[];
  allowPublicShares: boolean;
  userIsolationMode: string;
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
  permission?: AccessPermission;
  sharedBy?: string;
  grantId?: string;
  starred?: boolean;
  snippet?: string;
  matchLine?: number;
}

export interface StorageInfo {
  totalBytes: number;
  freeBytes: number;
  usedBytes?: number;
  homeBytes?: number;
  trashBytes?: number;
  quotaBytes?: number | null;
}

export interface StorageNode {
  name: string;
  path: string;
  kind: 'file' | 'dir';
  size: number;
  fileCount: number;
  children?: StorageNode[];
}

export interface StorageCategory {
  id: 'images' | 'videos' | 'audio' | 'documents' | 'archives' | 'code' | 'other';
  label: string;
  bytes: number;
  count: number;
}

export interface LargestFileItem {
  name: string;
  path: string;
  size: number;
  modified: string;
  mime: string;
}

export interface StorageMapResponse {
  rootPath: string;
  totalBytes: number;
  fileCount: number;
  dirCount: number;
  truncated: boolean;
  tree: StorageNode;
  categories: StorageCategory[];
  largestFiles: LargestFileItem[];
  quota: StorageInfo;
}

export interface DuplicateFileItem {
  name: string;
  path: string;
  modified: string;
}

export interface DuplicateGroup {
  hash: string;
  size: number;
  wastedBytes: number;
  files: DuplicateFileItem[];
}

export interface DuplicatesResponse {
  groups: DuplicateGroup[];
  totalWastedBytes: number;
  scannedFiles: number;
  truncated: boolean;
}

export interface TrashItemDto {
  id: string;
  name: string;
  originalPath: string;
  isDir: boolean;
  size: number;
  deletedAt: string;
  expiresAt: string;
  mimeType: string;
  extension: string;
  category: FileCategory;
}

export interface ListTrashResponse {
  path: string;
  scope: 'trash';
  permission: 'owner';
  breadcrumbs: BreadcrumbItem[];
  retentionDays: number;
  items: TrashItemDto[];
  storage: StorageInfo;
}

export interface ListFilesResponse {
  path: string;
  scope?: FileScope;
  permission?: AccessPermission;
  sharedBy?: string;
  breadcrumbs: BreadcrumbItem[];
  items: FileItem[];
  storage: StorageInfo;
}

export interface SearchFilesResponse {
  query: string;
  basePath: string;
  scope: 'search';
  items: FileItem[];
  truncated: boolean;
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
  mode?: 'download' | 'upload';
  hasPassword: boolean;
  expiresAt: string | null;
  maxDownloads: number | null;
  downloadCount: number;
  createdAt: string;
}

export interface DirectoryUserDto {
  id: string;
  username: string;
  displayName: string;
  email: string | null;
  authProvider: string;
}

export interface FileGrantDto {
  id: string;
  ownerId: string;
  ownerUsername: string;
  ownerDisplayName: string;
  granteeUserId: string;
  granteeUsername: string;
  granteeDisplayName: string;
  granteeEmail: string | null;
  filePath: string;
  name: string;
  isDir: boolean;
  permission: 'viewer' | 'editor';
  createdAt: string;
}

export interface RuntimeSettingsDto {
  appName: string;
  appBaseUrl: string;
  localAuthEnabled: boolean;
  allowPublicShares: boolean;
  trashRetentionDays?: number;
  defaultQuotaBytes?: number | null;
  webdavDeleteToTrash?: boolean;
}

export interface OidcConfigDto {
  issuerUrl: string;
  clientId: string;
  scopes: string;
  redirectUrl?: string | null;
  usernameClaim: string;
  groupsClaim: string;
  allowedGroup?: string | null;
  adminGroup?: string | null;
}

export interface LdapConfigDto {
  url: string;
  startTls: boolean;
  skipTlsVerify: boolean;
  bindDn: string;
  directBindTemplate: string;
  userBaseDn: string;
  userFilter: string;
  attrUsername: string;
  attrDisplayName: string;
  attrEmail: string;
  attrGroups: string;
  allowedGroup?: string | null;
  adminGroup?: string | null;
}

export interface IdentityProviderDto {
  id: string;
  name: string;
  kind: 'oidc' | 'ldap';
  enabled: boolean;
  priority: number;
  config: OidcConfigDto | LdapConfigDto | Record<string, any>;
  hasSecret: boolean;
  createdAt: string;
  updatedAt: string;
}

export interface AdminUserDto {
  id: string;
  username: string;
  displayName: string;
  email: string | null;
  authProvider: 'local' | 'oidc' | 'ldap';
  idpId: string | null;
  rootFolder: string;
  role: 'admin' | 'user';
  disabled: boolean;
  groups: string[];
  quotaBytes?: number | null;
  effectiveQuotaBytes?: number | null;
  usedBytes?: number;
  createdAt: string;
}

export interface ActiveSessionDto {
  id: string;
  userId: string;
  username: string;
  displayName: string;
  role: string;
  ipAddress: string;
  userAgent: string;
  createdAt: string;
  lastSeenAt: string;
  expiresAt: string;
  isCurrent: boolean;
}

export interface UserSessionDto {
  id: string;
  ipAddress: string;
  userAgent: string;
  createdAt: string;
  lastSeenAt: string;
  expiresAt: string;
  isCurrent: boolean;
}

export interface AuditLogEntryDto {
  id: string;
  actorUserId: string | null;
  actorUsername: string;
  action: string;
  target: string;
  detail: string;
  ipAddress: string;
  createdAt: string;
}

export interface PublicShareResponse {
  token: string;
  name: string;
  isDir: boolean;
  mode?: 'download' | 'upload';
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
  conflict?: ConflictStrategy;
  status: 'queued' | 'uploading' | 'assembling' | 'done' | 'skipped' | 'error' | 'cancelled';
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

export interface AppPasswordDto {
  id: string;
  label: string;
  tokenPrefix: string;
  lastUsedAt: string | null;
  createdAt: string;
}

export interface CreatedAppPasswordDto {
  id: string;
  label: string;
  tokenPrefix: string;
  token: string;
  createdAt: string;
}

export interface FileDetailsDto {
  name: string;
  path: string;
  parentPath: string | null;
  locationLabel: string;
  isDir: boolean;
  size: number;
  mimeType: string;
  extension: string;
  category: FileCategory;
  typeLabel: string;
  owner: string;
  permission: AccessPermission;
  modifiedAt: string;
  createdAt: string | null;
  accessedAt: string | null;
  permissionsMode: string | null;
  imageWidth: number | null;
  imageHeight: number | null;
  folderStats: {
    files: number;
    folders: number;
    directItems: number;
    truncated: boolean;
  } | null;
  starred: boolean | null;
  publicLinkCount: number | null;
  sharedWith: Array<{
    displayName: string;
    username: string;
    permission: 'viewer' | 'editor';
  }>;
  sha256: string | null;
  checksumTooLarge: boolean;
}
