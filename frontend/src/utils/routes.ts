export type AdminTab = 'idp' | 'users' | 'sessions' | 'audit' | 'system';
export type SharesTab = 'public' | 'users';

export interface ParsedRoute {
  virtualPath: string;
  adminTab: AdminTab;
  sharesTab: SharesTab;
}

const DEFAULT_ADMIN_TAB: AdminTab = 'idp';
const DEFAULT_SHARES_TAB: SharesTab = 'public';

function safeDecodeSegment(seg: string): string {
  try {
    return decodeURIComponent(seg);
  } catch {
    return seg;
  }
}

function splitCleanSegments(raw: string): string[] {
  return raw
    .split('/')
    .filter(Boolean)
    .map(safeDecodeSegment)
    .filter((s) => s !== '.' && s !== '..');
}

function encodeSegments(segments: string[]): string {
  return segments.map((s) => encodeURIComponent(s)).join('/');
}

function parseAdminTab(seg: string | undefined): AdminTab {
  switch (seg) {
    case 'users':
    case 'sessions':
    case 'audit':
    case 'system':
    case 'idp':
      return seg;
    default:
      return DEFAULT_ADMIN_TAB;
  }
}

function parseSharesTab(seg: string | undefined): SharesTab {
  return seg === 'users' ? 'users' : DEFAULT_SHARES_TAB;
}

/**
 * Parses the current browser `pathname` and `search` into Ferrodrive's internal virtual path
 * plus active sub-tab for `/admin/*` and `/shares/*`.
 * Also supports legacy `/?path=...` bookmarks for backwards compatibility.
 */
export function parseBrowserLocation(pathname: string, search = ''): ParsedRoute {
  const cleanPath = pathname.replace(/\/+$/, '') || '/';

  if (cleanPath === '/') {
    const legacy = new URLSearchParams(search).get('path');
    if (legacy && legacy.startsWith('/')) {
      return {
        virtualPath: legacy,
        adminTab: DEFAULT_ADMIN_TAB,
        sharesTab: DEFAULT_SHARES_TAB,
      };
    }
    return {
      virtualPath: '/',
      adminTab: DEFAULT_ADMIN_TAB,
      sharesTab: DEFAULT_SHARES_TAB,
    };
  }

  const segs = splitCleanSegments(cleanPath);
  const head = segs[0];
  const rest = segs.slice(1);

  switch (head) {
    case '@home':
    case 'files': {
      return {
        virtualPath: rest.length > 0 ? `/${rest.join('/')}` : '/',
        adminTab: DEFAULT_ADMIN_TAB,
        sharesTab: DEFAULT_SHARES_TAB,
      };
    }
    case '@shared':
    case 'shared': {
      return {
        virtualPath: rest.length > 0 ? `/@shared/${rest.join('/')}` : '/@shared',
        adminTab: DEFAULT_ADMIN_TAB,
        sharesTab: DEFAULT_SHARES_TAB,
      };
    }
    case '@starred':
    case 'starred':
      return { virtualPath: '/@starred', adminTab: DEFAULT_ADMIN_TAB, sharesTab: DEFAULT_SHARES_TAB };
    case '@recent':
    case 'recent':
      return { virtualPath: '/@recent', adminTab: DEFAULT_ADMIN_TAB, sharesTab: DEFAULT_SHARES_TAB };
    case '@trash':
    case 'trash':
      return { virtualPath: '/@trash', adminTab: DEFAULT_ADMIN_TAB, sharesTab: DEFAULT_SHARES_TAB };
    case '@storage':
    case 'storage':
      return { virtualPath: '/@storage', adminTab: DEFAULT_ADMIN_TAB, sharesTab: DEFAULT_SHARES_TAB };
    case '@shares':
    case 'shares':
      return {
        virtualPath: '/@shares',
        adminTab: DEFAULT_ADMIN_TAB,
        sharesTab: parseSharesTab(rest[0]),
      };
    case '@admin':
    case 'admin':
      return {
        virtualPath: '/@admin',
        adminTab: parseAdminTab(rest[0]),
        sharesTab: DEFAULT_SHARES_TAB,
      };
    default:
      return {
        virtualPath: '/',
        adminTab: DEFAULT_ADMIN_TAB,
        sharesTab: DEFAULT_SHARES_TAB,
      };
  }
}

/**
 * Builds a clean path-based browser URL from an internal virtual path and optional tab state.
 */
export function buildBrowserPath(
  virtualPath: string,
  opts?: { adminTab?: AdminTab; sharesTab?: SharesTab }
): string {
  const normalized = virtualPath.startsWith('/') ? virtualPath : `/${virtualPath}`;
  const trimmed = normalized.replace(/\/+$/, '') || '/';

  if (trimmed === '/') return '/';
  if (trimmed === '/@starred') return '/@starred';
  if (trimmed === '/@recent') return '/@recent';
  if (trimmed === '/@trash') return '/@trash';
  if (trimmed === '/@storage') return '/@storage';
  if (trimmed === '/@shares') {
    const tab = opts?.sharesTab ?? DEFAULT_SHARES_TAB;
    return tab === 'users' ? '/@shares/users' : '/@shares';
  }
  if (trimmed === '/@admin') {
    const tab = opts?.adminTab ?? DEFAULT_ADMIN_TAB;
    return tab === 'idp' ? '/@admin' : `/@admin/${tab}`;
  }
  if (trimmed === '/@shared' || trimmed.startsWith('/@shared/')) {
    const sub = trimmed.slice('/@shared'.length);
    const segs = splitCleanSegments(sub);
    return segs.length > 0 ? `/@shared/${encodeSegments(segs)}` : '/@shared';
  }

  const segs = splitCleanSegments(trimmed);
  return segs.length > 0 ? `/@home/${encodeSegments(segs)}` : '/';
}

/**
 * Updates the browser URL using History API only when the target path or query differs.
 */
export function syncBrowserUrl(
  browserPath: string,
  mode: 'push' | 'replace' = 'replace'
): void {
  if (window.location.pathname === browserPath && window.location.search === '') {
    return;
  }
  if (mode === 'push') {
    window.history.pushState({}, '', browserPath);
  } else {
    window.history.replaceState({}, '', browserPath);
  }
}
