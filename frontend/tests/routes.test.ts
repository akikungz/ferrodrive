import { describe, expect, it } from 'vitest';
import { buildBrowserPath, parseBrowserLocation } from '../src/utils/routes';

describe('routes helper', () => {
  it('round-trips Home root and nested folders under /@home including spaces, Thai, and reserved names', () => {
    expect(buildBrowserPath('/')).toBe('/');
    expect(parseBrowserLocation('/')).toEqual({
      virtualPath: '/',
      adminTab: 'idp',
      sharesTab: 'public',
    });

    const cases = [
      ['/Docs', '/@home/Docs'],
      ['/Docs/Project 2026', '/@home/Docs/Project%202026'],
      [
        '/เอกสาร/รูปภาพ',
        '/@home/%E0%B9%80%E0%B8%AD%E0%B8%81%E0%B8%AA%E0%B8%B2%E0%B8%A3/%E0%B8%A3%E0%B8%B9%E0%B8%9B%E0%B8%A0%E0%B8%B2%E0%B8%9E',
      ],
      ['/admin', '/@home/admin'],
      ['/storage', '/@home/storage'],
      ['/api/notes', '/@home/api/notes'],
    ] as const;

    for (const [virtualPath, browserPath] of cases) {
      expect(buildBrowserPath(virtualPath)).toBe(browserPath);
      expect(parseBrowserLocation(browserPath).virtualPath).toBe(virtualPath);
    }

    expect(parseBrowserLocation('/@home').virtualPath).toBe('/');
    expect(parseBrowserLocation('/@home/').virtualPath).toBe('/');
    expect(parseBrowserLocation('/files/Docs').virtualPath).toBe('/Docs');
  });

  it('round-trips /@* special views and shared grant paths', () => {
    expect(buildBrowserPath('/@shared')).toBe('/@shared');
    expect(parseBrowserLocation('/@shared').virtualPath).toBe('/@shared');

    expect(buildBrowserPath('/@shared/grant-123/Sub Folder')).toBe(
      '/@shared/grant-123/Sub%20Folder'
    );
    expect(parseBrowserLocation('/@shared/grant-123/Sub%20Folder').virtualPath).toBe(
      '/@shared/grant-123/Sub Folder'
    );

    expect(buildBrowserPath('/@starred')).toBe('/@starred');
    expect(parseBrowserLocation('/@starred').virtualPath).toBe('/@starred');

    expect(buildBrowserPath('/@recent')).toBe('/@recent');
    expect(parseBrowserLocation('/@recent').virtualPath).toBe('/@recent');

    expect(buildBrowserPath('/@trash')).toBe('/@trash');
    expect(parseBrowserLocation('/@trash').virtualPath).toBe('/@trash');

    expect(buildBrowserPath('/@storage')).toBe('/@storage');
    expect(parseBrowserLocation('/@storage').virtualPath).toBe('/@storage');

    // Backwards-compatible non-@ aliases
    expect(parseBrowserLocation('/storage').virtualPath).toBe('/@storage');
    expect(parseBrowserLocation('/shared/g1/sub').virtualPath).toBe('/@shared/g1/sub');
    expect(parseBrowserLocation('/admin/users')).toEqual({
      virtualPath: '/@admin',
      adminTab: 'users',
      sharesTab: 'public',
    });
    expect(parseBrowserLocation('/shares/users')).toEqual({
      virtualPath: '/@shares',
      adminTab: 'idp',
      sharesTab: 'users',
    });
  });

  it('supports deep-linked /@shares and /@admin sub-tabs', () => {
    expect(buildBrowserPath('/@shares', { sharesTab: 'public' })).toBe('/@shares');
    expect(buildBrowserPath('/@shares', { sharesTab: 'users' })).toBe('/@shares/users');
    expect(parseBrowserLocation('/@shares')).toEqual({
      virtualPath: '/@shares',
      adminTab: 'idp',
      sharesTab: 'public',
    });
    expect(parseBrowserLocation('/@shares/users')).toEqual({
      virtualPath: '/@shares',
      adminTab: 'idp',
      sharesTab: 'users',
    });

    expect(buildBrowserPath('/@admin', { adminTab: 'idp' })).toBe('/@admin');
    for (const tab of ['users', 'sessions', 'audit', 'system'] as const) {
      expect(buildBrowserPath('/@admin', { adminTab: tab })).toBe(`/@admin/${tab}`);
      expect(parseBrowserLocation(`/@admin/${tab}`)).toEqual({
        virtualPath: '/@admin',
        adminTab: tab,
        sharesTab: 'public',
      });
    }
    expect(parseBrowserLocation('/@admin/unknown').adminTab).toBe('idp');
  });

  it('parses legacy /?path= query bookmarks and falls back on unknown routes', () => {
    expect(parseBrowserLocation('/', '?path=%2F%40storage').virtualPath).toBe('/@storage');
    expect(parseBrowserLocation('/', '?path=%2FDocs%2FSub').virtualPath).toBe('/Docs/Sub');
    expect(parseBrowserLocation('/', '?path=relative').virtualPath).toBe('/');
    expect(parseBrowserLocation('/nonexistent/route').virtualPath).toBe('/');
  });
});
