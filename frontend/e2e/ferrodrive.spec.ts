import fs from 'node:fs';
import { expect, test } from '@playwright/test';

function readBootstrapPassword(): string {
  const logFile = process.env.E2E_LOG_FILE || '/tmp/ferrodrive-e2e.log';
  const raw = fs.readFileSync(logFile, 'utf8');
  const ansiRegex = new RegExp(`${String.fromCharCode(0x1b)}\\[[0-9;]*m`, 'g');
  const clean = raw.replace(ansiRegex, '');
  const match = clean.match(/password=([A-Za-z0-9]+)/);
  if (!match) {
    throw new Error(`Bootstrap admin password not found in ${logFile}`);
  }
  return match[1];
}

test.describe.serial('Ferrodrive End-to-End Browser Flows', () => {
  test('login, mkdir, upload markdown, preview modal, view toggle, and dark mode', async ({
    page,
  }) => {
    await page.goto('/');
    await expect(page.getByRole('heading', { name: 'Ferrodrive' })).toBeVisible();

    await page.getByLabel('Username').fill('admin');
    await page.getByLabel('Password').fill(readBootstrapPassword());
    await page.getByRole('button', { name: 'Sign in' }).click();

    await expect(page.getByText('This folder is empty')).toBeVisible();

    // Create folder "Docs"
    await page.getByRole('button', { name: 'New Folder' }).first().click();
    await page.getByPlaceholder('Untitled folder').fill('Docs');
    await page.getByRole('button', { name: 'Create' }).click();
    await expect(page.getByText('Docs', { exact: true })).toBeVisible();

    // Navigate into Docs
    await page.getByText('Docs', { exact: true }).dblclick();
    await expect(page.getByText('This folder is empty')).toBeVisible();

    // Upload readme.md via hidden file input
    const fileInput = page.locator('input[type="file"]:not([webkitdirectory])');
    await fileInput.setInputFiles({
      name: 'readme.md',
      mimeType: 'text/markdown',
      buffer: Buffer.from('# Ferrodrive Browser Test\n\nEverything works smoothly!'),
    });

    await expect(page.getByText('readme.md', { exact: true }).first()).toBeVisible();
    await expect(page.getByText('1 upload complete')).toBeVisible();

    // Open Markdown Preview modal & toggle Raw/Rendered + edit & save
    await page.getByText('readme.md', { exact: true }).first().dblclick();
    await expect(page.getByRole('heading', { name: 'Ferrodrive Browser Test' })).toBeVisible();
    await page.getByRole('button', { name: 'Raw' }).click();
    await expect(page.locator('pre')).toContainText('# Ferrodrive Browser Test');
    await page.getByRole('button', { name: 'Rendered' }).click();
    await expect(page.getByRole('heading', { name: 'Ferrodrive Browser Test' })).toBeVisible();

    // Edit & save inline markdown content (with line numbers & syntax footer)
    await page.getByRole('button', { name: 'Edit' }).click();
    await expect(page.getByText('Markdown', { exact: true })).toBeVisible();
    await expect(page.getByText('Ln 1, Col 1')).toBeVisible();
    await page
      .getByLabel('File editor')
      .fill('# Ferrodrive Browser Test\n\nEdited inline in browser!');
    await page.getByRole('button', { name: 'Save' }).click();
    await expect(page.locator('p', { hasText: 'Edited inline in browser!' })).toBeVisible();
    await page.keyboard.press('Escape');

    // Star readme.md and verify via Sidebar Starred & Recent + collapse toggle
    await page.getByRole('button', { name: 'Star readme.md' }).click();
    await page.getByRole('button', { name: 'Starred' }).click();
    await expect(page.getByRole('main').getByText('readme.md', { exact: true })).toBeVisible();
    await page.getByRole('button', { name: 'Recent' }).click();
    await expect(page.getByRole('main').getByText('readme.md', { exact: true })).toBeVisible();

    // Collapse and re-expand slim sidebar
    await page.getByRole('button', { name: 'Collapse sidebar' }).click();
    await page.getByRole('button', { name: 'Expand sidebar' }).click();

    // Recursive search from My Home finds /Docs/readme.md
    await page.getByRole('button', { name: 'My Home' }).click();
    await page.getByRole('button', { name: 'Toggle recursive search' }).click();
    await page.getByPlaceholder('Search all subfolders (Ctrl+K)...').fill('readme');
    await expect(page.getByRole('main').getByText('readme.md', { exact: true })).toBeVisible();
    await expect(page.getByRole('main').getByText('/Docs')).toBeVisible();
    await page.getByRole('button', { name: 'Clear search' }).click();
    await page.getByRole('button', { name: 'Toggle recursive search' }).click();

    // Toggle Grid / List view inside Docs
    await page.getByText('Docs', { exact: true }).dblclick();
    await page.getByRole('button', { name: 'Grid view' }).click();
    await expect(page.getByRole('main').getByText('readme.md', { exact: true })).toBeVisible();
    await page.getByRole('button', { name: 'List view' }).click();
    await expect(page.locator('table')).toBeVisible();

    // Toggle Dark theme via User menu
    await page.getByRole('button', { name: 'User menu' }).click();
    await page.getByRole('button', { name: 'Dark' }).click();
    await expect(page.locator('html')).toHaveClass(/dark/);
    await page.getByRole('button', { name: 'Light' }).click();
    await expect(page.locator('html')).not.toHaveClass(/dark/);
  });

  test('zero-restart admin settings UI: add OIDC provider, create user bob, rename app', async ({
    page,
  }) => {
    await page.goto('/');
    await page.getByLabel('Username').fill('admin');
    await page.getByLabel('Password').fill(readBootstrapPassword());
    await page.getByRole('button', { name: 'Sign in' }).click();
    await expect(page.getByText('Docs', { exact: true })).toBeVisible();

    // Open Admin Settings
    await page.getByRole('button', { name: 'User menu' }).click();
    await page.getByRole('button', { name: /Admin Settings/i }).click();
    await expect(page.getByRole('heading', { name: 'Admin Settings' })).toBeVisible();

    // Add OIDC provider
    await page.getByRole('button', { name: 'Add OIDC' }).click();
    await page.getByLabel('Provider ID (slug)').fill('pocket-id');
    await page.getByLabel('Display Name').fill('Pocket ID');
    await page.getByLabel('Issuer URL').fill('https://id.example.com');
    await page.getByLabel('Client ID').fill('ferrodrive-web');
    await page.getByRole('button', { name: 'Save Provider' }).click();
    await expect(page.getByText('Pocket ID', { exact: true })).toBeVisible();

    // Create local user bob
    await page.getByRole('button', { name: /Users & Roles/i }).click();
    await page.getByRole('button', { name: 'New Local User' }).click();
    await page.getByPlaceholder('Username (e.g. alice)').fill('bob');
    await page.getByPlaceholder('Display Name').fill('Bob Collaborator');
    await page.getByPlaceholder('Password (min 8 chars)').fill('BobPassword!2026');
    await page.getByRole('button', { name: 'Create User' }).click();
    await expect(page.getByText('Bob Collaborator')).toBeVisible();

    // Rename app in System tab
    await page.getByRole('button', { name: 'System' }).click();
    await page.getByLabel('Application Name').fill('Ferrodrive Cloud');
    await page.getByRole('button', { name: 'Save System Settings' }).click();
    await expect(page.getByText(/System settings saved/i)).toBeVisible();

    // Logout -> verify dynamic app name + Pocket ID button appear immediately
    await page.getByRole('button', { name: 'User menu' }).click();
    await page.getByRole('button', { name: 'Logout' }).click();

    await expect(page.getByRole('heading', { name: 'Ferrodrive Cloud' })).toBeVisible();
    await expect(page.getByRole('link', { name: 'Pocket ID' })).toBeVisible();
  });

  test('user-to-user sharing (/@shared Editor) and password-protected public share link', async ({
    browser,
    page,
  }) => {
    // 1. Admin logs in and shares Docs with Bob (Editor) + creates password public link
    await page.goto('/');
    await page.getByLabel('Username').fill('admin');
    await page.getByLabel('Password').fill(readBootstrapPassword());
    await page.getByRole('button', { name: 'Sign in' }).click();

    const docsRow = page.locator('tr', { hasText: 'Docs' });
    await expect(docsRow).toBeVisible();
    await docsRow.click();
    await page.getByRole('button', { name: 'Share', exact: true }).first().click();
    await expect(page.getByRole('heading', { name: 'Share "Docs"' })).toBeVisible();

    // Grant Editor access to Bob Collaborator
    await page.locator('select').nth(1).selectOption('editor');
    await page.getByRole('button', { name: 'Grant Access' }).click();
    await expect(page.getByText('Granted editor access to Bob Collaborator')).toBeVisible();

    // Create password-protected public share link
    await page.getByRole('button', { name: /Public Links/i }).click();
    await page.getByPlaceholder('Leave empty for no password').fill('sharepw');
    await page.getByRole('button', { name: /Create & Copy Link/i }).click();
    await expect(page.getByText(/Share link created/i)).toBeVisible();

    // Fetch token directly from authenticated admin session API
    const shareRes = await page.request.get('/api/shares?path=/Docs');
    const shareData = await shareRes.json();
    const token: string = shareData.shares[0].token;
    expect(token).toBeTruthy();

    // 2. Incognito visitor opens /s/{token} -> wrong pw fails, right pw unlocks folder contents
    const anonCtx = await browser.newContext();
    const anonPage = await anonCtx.newPage();
    await anonPage.goto(`/s/${token}`);
    await expect(anonPage.getByText('This shared link is password protected.')).toBeVisible();

    await anonPage.getByPlaceholder('Enter password').fill('wrongpw');
    await anonPage.getByRole('button', { name: 'Unlock' }).click();
    await expect(anonPage.getByText(/Incorrect password/i)).toBeVisible();

    await anonPage.getByPlaceholder('Enter password').fill('sharepw');
    await anonPage.getByRole('button', { name: 'Unlock' }).click();
    await expect(anonPage.getByText('readme.md', { exact: true })).toBeVisible();
    await anonCtx.close();

    // 3. Bob logs in -> sees empty My Home -> opens Shared -> enters Docs -> creates BobNotes subfolder
    const bobCtx = await browser.newContext();
    const bobPage = await bobCtx.newPage();
    await bobPage.goto('/');
    await bobPage.getByLabel('Username').fill('bob');
    await bobPage.getByLabel('Password').fill('BobPassword!2026');
    await bobPage.getByRole('button', { name: 'Sign in' }).click();

    await expect(bobPage.getByText('This folder is empty')).toBeVisible();
    await bobPage.getByRole('button', { name: 'Shared with me' }).click();
    await expect(bobPage.getByText('Docs', { exact: true })).toBeVisible();

    await bobPage.getByText('Docs', { exact: true }).dblclick();
    await expect(bobPage.getByText('readme.md', { exact: true })).toBeVisible();

    await bobPage.getByRole('button', { name: 'New Folder' }).first().click();
    await bobPage.getByPlaceholder('Untitled folder').fill('BobNotes');
    await bobPage.getByRole('button', { name: 'Create' }).click();
    await expect(bobPage.getByText('BobNotes', { exact: true })).toBeVisible();
    await bobCtx.close();
  });

  test('v0.2.0 flows: new file editor, upload conflict keep-both, trash restore/empty, and admin quotas', async ({
    page,
  }) => {
    await page.goto('/');
    await page.getByLabel('Username').fill('admin');
    await page.getByLabel('Password').fill(readBootstrapPassword());
    await page.getByRole('button', { name: 'Sign in' }).click();
    await expect(page.getByText('Docs', { exact: true })).toBeVisible();

    // 1. Create new file via UI -> auto-opens inline editor
    await page.getByRole('button', { name: 'New File' }).click();
    await page.getByPlaceholder('notes.md').fill('scratch.md');
    await page.getByRole('button', { name: 'Create' }).click();
    await expect(page.getByLabel('File editor')).toBeVisible();
    await page.getByLabel('File editor').fill('# Scratch Note\n\nCreated via New File!');
    await page.getByRole('button', { name: 'Save' }).click();
    await expect(page.getByRole('heading', { name: 'Scratch Note' })).toBeVisible();
    await page.keyboard.press('Escape');
    await expect(page.getByRole('main').getByText('scratch.md', { exact: true })).toBeVisible();

    // 2. Upload duplicate scratch.md -> ConflictModal -> Keep Both -> scratch (1).md
    const fileInput = page.locator('input[type="file"]:not([webkitdirectory])');
    await fileInput.setInputFiles({
      name: 'scratch.md',
      mimeType: 'text/markdown',
      buffer: Buffer.from('# Duplicate Scratch'),
    });
    await expect(page.getByText('"scratch.md" already exists')).toBeVisible();
    await page.getByRole('button', { name: /Keep Both/i }).click();
    await expect(page.getByRole('main').getByText('scratch (1).md', { exact: true })).toBeVisible();

    // 3. Soft-delete scratch (1).md -> Trash -> Restore -> back in My Home
    const dupRow = page.locator('tr', { hasText: 'scratch (1).md' });
    await dupRow.click();
    await page.getByRole('button', { name: 'Delete', exact: true }).click();
    await expect(page.getByText('Move "scratch (1).md" to Trash?')).toBeVisible();
    await page.getByRole('button', { name: 'Move to Trash' }).click();
    await expect(page.getByRole('main').getByText('scratch (1).md', { exact: true })).toHaveCount(0);

    await page.getByRole('button', { name: 'Trash', exact: true }).click();
    await expect(page.getByRole('main').getByText('scratch (1).md', { exact: true })).toBeVisible();
    await page.getByRole('button', { name: 'Restore scratch (1).md' }).click();
    await expect(page.getByText('Trash is empty')).toBeVisible();

    await page.getByRole('button', { name: 'My Home' }).click();
    await expect(page.getByRole('main').getByText('scratch (1).md', { exact: true })).toBeVisible();

    // 4. Trash scratch (1).md again and Empty Trash
    await page.locator('tr', { hasText: 'scratch (1).md' }).click();
    await page.getByRole('button', { name: 'Delete', exact: true }).click();
    await page.getByRole('button', { name: 'Move to Trash' }).click();
    await expect(page.getByRole('main').getByText('scratch (1).md', { exact: true })).toHaveCount(0);
    await page.getByRole('button', { name: 'Trash', exact: true }).click();
    await page.getByRole('button', { name: 'Empty Trash' }).click();
    await page.getByRole('button', { name: 'Empty Trash' }).last().click();
    await expect(page.getByText('Trash is empty')).toBeVisible();

    // 5. Verify Admin Settings shows Storage / Quota column and Trash Retention / Default Quota controls
    await page.getByRole('button', { name: 'User menu' }).click();
    await page.getByRole('button', { name: /Admin Settings/i }).click();
    await page.getByRole('button', { name: /Users & Roles/i }).click();
    await expect(page.getByRole('columnheader', { name: 'Storage / Quota' })).toBeVisible();
    await page.getByRole('button', { name: 'System' }).click();
    await expect(page.getByText('Trash Retention (days)')).toBeVisible();
    await expect(page.getByText('Default User Storage Quota (optional)')).toBeVisible();
  });

  test('v0.3.0 flows: WebP image thumbnails in grid view, admin sessions, and audit logs', async ({
    page,
  }) => {
    await page.goto('/');
    await page.getByLabel('Username').fill('admin');
    await page.getByLabel('Password').fill(readBootstrapPassword());
    await page.getByRole('button', { name: 'Sign in' }).click();
    await expect(page.getByText('Docs', { exact: true })).toBeVisible();

    // 1. Upload valid 1x1 PNG and verify Grid view requests WebP thumbnail with 200 OK
    const tinyPng = Buffer.from(
      'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==',
      'base64'
    );
    const fileInput = page.locator('input[type="file"]:not([webkitdirectory])');
    await fileInput.setInputFiles({
      name: 'pixel.png',
      mimeType: 'image/png',
      buffer: tinyPng,
    });
    await expect(page.getByRole('main').getByText('pixel.png', { exact: true })).toBeVisible();

    const thumbRespPromise = page.waitForResponse(
      (res) => res.url().includes('/api/files/thumbnail') && res.url().includes('pixel.png')
    );
    await page.getByRole('button', { name: 'Grid view' }).click();
    const thumbResp = await thumbRespPromise;
    expect(thumbResp.status()).toBe(200);
    expect(thumbResp.headers()['content-type']).toBe('image/webp');
    await page.getByRole('button', { name: 'List view' }).click();

    // 2. Verify Admin Sessions and Audit Log tabs
    await page.getByRole('button', { name: 'User menu' }).click();
    await page.getByRole('button', { name: /Admin Settings/i }).click();
    await page.getByRole('button', { name: 'Sessions' }).click();
    await expect(page.getByText('current', { exact: true })).toBeVisible();
    await expect(page.getByRole('columnheader', { name: 'Device / Browser' })).toBeVisible();

    await page.getByRole('button', { name: 'Audit Log' }).click();
    await expect(page.getByText('auth.login').first()).toBeVisible();
  });

  test('v0.4.0 flows: dual quota/shared sidebar, storage analyzer treemap & duplicates, and file drop share', async ({
    page,
    browser,
  }) => {
    await page.goto('/');
    await page.getByLabel('Username').fill('admin');
    await page.getByLabel('Password').fill(readBootstrapPassword());
    await page.getByRole('button', { name: 'Sign in' }).click();
    await expect(page.getByText('Docs', { exact: true })).toBeVisible();

    // 1. Sidebar always shows BOTH My usage AND Shared storage
    const aside = page.locator('aside').first();
    await expect(aside.getByText('My usage')).toBeVisible();
    await expect(aside.getByText('Shared storage')).toBeVisible();

    // 2. Upload two identical files so Duplicate Finder detects them
    const dupContent = Buffer.from('ferrodrive-v040-duplicate-content-'.repeat(40));
    const fileInput = page.locator('input[type="file"]:not([webkitdirectory])');
    await fileInput.setInputFiles([
      { name: 'dup-one.txt', mimeType: 'text/plain', buffer: dupContent },
      { name: 'dup-two.txt', mimeType: 'text/plain', buffer: dupContent },
    ]);
    await expect(page.getByRole('main').getByText('dup-one.txt', { exact: true })).toBeVisible();
    await expect(page.getByRole('main').getByText('dup-two.txt', { exact: true })).toBeVisible();
    // Dismiss completed upload tray so it doesn't cover lower buttons
    await page.getByTitle('Dismiss').click();

    // 3. Navigate to /@storage (Storage Analyzer)
    await page.getByRole('button', { name: 'Storage', exact: true }).click();
    await expect(page.getByRole('heading', { name: 'Storage Analyzer' })).toBeVisible();
    await expect(page.getByText('My Quota & Usage')).toBeVisible();
    await expect(page.getByText('Shared Storage (Disk)')).toBeVisible();
    await expect(page.getByRole('heading', { name: 'Largest Files' })).toBeVisible();
    await expect(page.getByRole('cell', { name: /dup-one\.txt/ })).toBeVisible();

    await page.getByRole('button', { name: 'Scan for Duplicates' }).click();
    await expect(page.getByText(/Found 1 duplicate group/)).toBeVisible();
    await expect(page.getByText(/Reclaimable:/)).toBeVisible();

    // Verify fixed viewport-locked sidebar does not stretch or scroll with main content
    const vp = page.viewportSize()!;
    const asideBoxBefore = await aside.boundingBox();
    expect(asideBoxBefore).not.toBeNull();
    expect(Math.abs(asideBoxBefore!.height - (vp.height - 56))).toBeLessThanOrEqual(2);
    expect(asideBoxBefore!.y).toBe(56);
    const homeBtnBox = await aside.getByRole('button', { name: 'My Home' }).boundingBox();
    const sharedStorageBox = await aside.getByText('Shared storage').boundingBox();
    expect(homeBtnBox!.y).toBeGreaterThanOrEqual(56);
    expect(sharedStorageBox!.y + sharedStorageBox!.height).toBeLessThanOrEqual(vp.height);

    await page.locator('main').evaluate((el) => {
      el.scrollTop = 300;
    });
    const asideBoxAfter = await aside.boundingBox();
    expect(asideBoxAfter!.y).toBe(56);

    // 4. Create a File Drop (upload-only) public share link on /DropBox and test as anonymous user
    await aside.getByRole('button', { name: 'My Home' }).click();
    await page.getByRole('button', { name: 'New Folder' }).first().click();
    await page.getByPlaceholder('Untitled folder').fill('DropBox');
    await page.getByRole('button', { name: 'Create' }).click();
    await expect(page.getByRole('main').getByText('DropBox', { exact: true })).toBeVisible();

    // Put a private file inside DropBox
    await page.getByRole('main').getByText('DropBox', { exact: true }).dblclick();
    await page.getByRole('button', { name: 'New File' }).first().click();
    await page.getByPlaceholder('notes.md').fill('private-existing.txt');
    await page.getByRole('button', { name: 'Create' }).click();
    await expect(page.getByLabel('File editor')).toBeVisible();
    await page.getByLabel('File editor').fill('do not leak');
    await page.getByRole('button', { name: 'Save' }).click();
    await expect(page.getByLabel('File editor')).toHaveCount(0);
    await expect(page.getByText('do not leak')).toBeVisible();
    await page.keyboard.press('Escape');
    await expect(page.getByText('do not leak')).toHaveCount(0);
    await aside.getByRole('button', { name: 'My Home' }).click();
    await expect(page.getByRole('main').getByText('DropBox', { exact: true })).toBeVisible();

    // Open Share modal on DropBox -> Public Links -> File Drop (Upload Only)
    const dropRow = page.locator('tr', { hasText: 'DropBox' });
    await dropRow.click();
    await page.getByRole('button', { name: 'Share', exact: true }).first().click();
    await page.getByRole('button', { name: /Public Links/i }).click();
    await page.getByRole('button', { name: 'File Drop (Upload Only)' }).click();
    await page.getByRole('button', { name: /Create & Copy Link/i }).click();
    await expect(page.getByText('File Drop', { exact: true })).toBeVisible();

    const sharesData = await page.evaluate(async () => {
      const r = await fetch('/api/shares?path=/DropBox', { credentials: 'include' });
      return r.json();
    });
    const dropToken = sharesData.shares[0].token as string;
    await page.keyboard.press('Escape');

    // Open /s/<token> in an anonymous context
    const anonCtx = await browser.newContext();
    const anonPage = await anonCtx.newPage();
    await anonPage.goto(`/s/${dropToken}`);
    await expect(anonPage.getByText(/Upload files to/i)).toBeVisible();
    await expect(anonPage.getByText('private-existing.txt')).toHaveCount(0);
    await expect(anonPage.getByRole('link', { name: /Download/i })).toHaveCount(0);

    await anonPage.locator('input[type="file"]').setInputFiles({
      name: 'guest-upload.txt',
      mimeType: 'text/plain',
      buffer: Buffer.from('hello from public file drop'),
    });
    await expect(anonPage.getByText('Uploaded', { exact: true })).toBeVisible();
    await anonCtx.close();

    // Verify owner sees guest-upload.txt inside /DropBox
    await page.getByRole('main').getByText('DropBox', { exact: true }).dblclick();
    await expect(
      page.getByRole('main').getByText('guest-upload.txt', { exact: true })
    ).toBeVisible();
  });

  test('v0.5.0 flows: full-text content search, WebDAV app passwords, and admin SQLite backup', async ({
    page,
  }) => {
    await page.goto('/');
    await page.getByLabel('Username').fill('admin');
    await page.getByLabel('Password').fill(readBootstrapPassword());
    await page.getByRole('button', { name: 'Sign in' }).click();
    await expect(page.getByText('Docs', { exact: true })).toBeVisible();

    // 1. Create a file with unique body text and search via All + Text content search
    await page.getByRole('button', { name: 'New File' }).first().click();
    await page.getByPlaceholder('notes.md').fill('search-target.md');
    await page.getByRole('button', { name: 'Create' }).click();
    await expect(page.getByLabel('File editor')).toBeVisible();
    await page
      .getByLabel('File editor')
      .fill('Intro line\nFound needle: quantum-ferro-needle-42\nEnd line');
    await page.getByRole('button', { name: 'Save' }).click();
    await expect(page.getByLabel('File editor')).toHaveCount(0);
    await page.keyboard.press('Escape');

    await page.getByRole('button', { name: 'Toggle recursive search' }).click();
    await page.getByRole('button', { name: 'Toggle content search' }).click();
    await page
      .getByPlaceholder('Search all subfolders (Ctrl+K)...')
      .fill('quantum-ferro-needle-42');
    await expect(
      page.getByRole('main').getByText('search-target.md', { exact: true })
    ).toBeVisible();
    await expect(
      page.getByRole('main').getByText(/quantum-ferro-needle-42/)
    ).toBeVisible();
    await page.getByRole('button', { name: 'Clear search' }).click();

    // 2. App Passwords & built-in RFC 4918 WebDAV server
    await page.getByRole('button', { name: 'User menu' }).click();
    await page.getByRole('button', { name: 'App Passwords (WebDAV)' }).click();
    await page.getByLabel('App password label').fill('Playwright DAV');
    await page.getByRole('button', { name: 'Generate' }).click();
    const tokenEl = page.getByTestId('new-app-password-token');
    await expect(tokenEl).toBeVisible();
    const apToken = (await tokenEl.innerText()).trim();
    expect(apToken.startsWith('fdap_')).toBe(true);

    const basicAuth = 'Basic ' + Buffer.from(`admin:${apToken}`).toString('base64');
    const putRes = await page.request.fetch('/dav/from-webdav.txt', {
      method: 'PUT',
      headers: { Authorization: basicAuth },
      data: 'uploaded via webdav e2e',
    });
    expect(putRes.status()).toBe(201);

    const pfRes = await page.request.fetch('/dav/', {
      method: 'PROPFIND',
      headers: { Authorization: basicAuth, Depth: '1' },
    });
    expect(pfRes.status()).toBe(207);
    expect(await pfRes.text()).toContain('from-webdav.txt');

    await page.getByRole('button', { name: 'Revoke' }).click();
    await expect(page.getByText('No app passwords created yet.')).toBeVisible();

    const pfAfter = await page.request.fetch('/dav/', {
      method: 'PROPFIND',
      headers: { Authorization: basicAuth, Depth: '1' },
    });
    expect(pfAfter.status()).toBe(401);

    await page.keyboard.press('Escape');
    await page.reload();
    await expect(
      page.getByRole('main').getByText('from-webdav.txt', { exact: true })
    ).toBeVisible();

    // 3. Admin Settings -> System -> Online SQLite Backup
    await page.getByRole('button', { name: 'User menu' }).click();
    await page.getByRole('button', { name: /Admin Settings/i }).click();
    await page.getByRole('button', { name: 'System' }).click();
    await expect(page.getByText('Database Backup')).toBeVisible();

    const backupRes = await page.request.get('/api/admin/backup');
    expect(backupRes.status()).toBe(200);
    const backupBuf = await backupRes.body();
    expect(backupBuf.subarray(0, 15).toString('utf8')).toBe('SQLite format 3');
  });

  test('details inspector pane, full-page /@admin console, and full-page /@shares tabs', async ({
    page,
  }) => {
    await page.goto('/');
    await page.getByLabel('Username').fill('admin');
    await page.getByLabel('Password').fill(readBootstrapPassword());
    await page.getByRole('button', { name: 'Sign in' }).click();
    await expect(page.getByText('Docs', { exact: true })).toBeVisible();

    // 1. Open File Details Inspector on pixel.png (1x1 PNG from earlier test)
    await page.locator('tr', { hasText: 'pixel.png' }).click();
    await page.getByRole('button', { name: 'Toggle details panel' }).click();
    const inspector = page.getByRole('complementary', { name: 'File details' }).first();
    await expect(inspector).toBeVisible();
    await expect(inspector.getByText('PNG Image').first()).toBeVisible();
    await expect(inspector.getByText(/1 × 1 px/).first()).toBeVisible();
    await expect(inspector.getByRole('button', { name: 'My Home' })).toBeVisible();

    // Compute on-demand SHA-256 checksum
    await inspector.getByRole('button', { name: 'Calculate SHA-256' }).click();
    const shaEl = inspector.getByTestId('details-sha256');
    await expect(shaEl).toBeVisible();
    const sha = (await shaEl.innerText()).trim();
    expect(sha).toMatch(/^[0-9a-f]{64}$/);

    // Switch selection to Docs folder and check folder stats
    await page.locator('tr', { hasText: 'Docs' }).click();
    await expect(inspector.getByText('Folder', { exact: true }).first()).toBeVisible();
    await expect(inspector.getByText(/\d+ file/).first()).toBeVisible();
    await inspector.getByRole('button', { name: 'Close details panel' }).click();

    // 2. Full-page Share Links & Access Manager (/@shares & /@shares/users)
    const aside = page.locator('aside').first();
    await aside.getByRole('button', { name: 'Share Links' }).click();
    await expect(page).toHaveURL(/\/@shares$/);
    await expect(page.getByRole('heading', { name: 'Share Links & Access' })).toBeVisible();
    await expect(page.getByRole('button', { name: /Public Links/i })).toBeVisible();
    await expect(page.getByText('File Drop', { exact: true }).first()).toBeVisible();

    await page.getByRole('button', { name: /Shared with Users/i }).click();
    await expect(page).toHaveURL(/\/@shares\/users$/);
    await expect(page.getByText('Bob Collaborator')).toBeVisible();
    await expect(
      page.getByLabel('Permission for Bob Collaborator on Docs')
    ).toBeVisible();

    // 3. Full-page Admin Console (/@admin & /@admin/users)
    await aside.getByRole('button', { name: 'Admin', exact: true }).click();
    await expect(page).toHaveURL(/\/@admin$/);
    await expect(page.getByRole('heading', { name: 'Admin Settings' })).toBeVisible();
    for (const tabLabel of [
      /Identity Providers/i,
      /Users & Roles/i,
      /Sessions/i,
      /Audit Log/i,
      /^System$/i,
    ]) {
      await expect(page.getByRole('button', { name: tabLabel }).first()).toBeVisible();
    }
    await page.getByRole('button', { name: /Users & Roles/i }).click();
    await expect(page).toHaveURL(/\/@admin\/users$/);

    // 4. Nested Home path (/@home/Docs) + browser Back returns to /
    await aside.getByRole('button', { name: 'My Home' }).click();
    await expect(page).toHaveURL(/\/$/);
    await page.getByRole('main').getByText('Docs', { exact: true }).dblclick();
    await expect(page).toHaveURL(/\/@home\/Docs$/);
    await page.goBack();
    await expect(page).toHaveURL(/\/$/);

    // 5. Direct deep links to /@storage and /@admin/users load cleanly
    await page.goto('/@storage');
    await expect(page).toHaveURL(/\/@storage$/);
    await expect(page.getByRole('heading', { name: 'Storage Analyzer' })).toBeVisible();
    await page.goto('/@admin/users');
    await expect(page).toHaveURL(/\/@admin\/users$/);
    await expect(page.getByRole('button', { name: 'New Local User' })).toBeVisible();
  });

  test('v1.0.0-rc.1 flows: self-service active sessions modal and audit filters', async ({
    page,
  }) => {
    await page.goto('/');
    await page.getByLabel('Username').fill('admin');
    await page.getByLabel('Password').fill(readBootstrapPassword());
    await page.getByRole('button', { name: 'Sign in' }).click();
    await expect(page.getByText('Docs', { exact: true })).toBeVisible();

    // Open Active Sessions modal from Avatar Menu
    await page.getByRole('button', { name: 'User menu' }).click();
    await page.getByRole('button', { name: 'Active Sessions' }).click();
    await expect(page.getByRole('heading', { name: 'Active Sessions' })).toBeVisible();
    await expect(page.getByText('current', { exact: true })).toBeVisible();
    await page.keyboard.press('Escape');
    await expect(page.getByRole('heading', { name: 'Active Sessions' })).toBeHidden();

    // Verify new Audit Log filter options (Grants & WebDAV)
    await page.goto('/@admin/audit');
    const actionSelect = page.getByLabel('Filter audit action');
    await expect(actionSelect).toBeVisible();
    await expect(actionSelect.locator('option[value="grant."]')).toHaveCount(1);
    await expect(actionSelect.locator('option[value="webdav."]')).toHaveCount(1);
    await page.goto('/@admin/system');
    await expect(page.getByText('Move WebDAV deletes to Trash')).toBeVisible();
    await expect(page.getByTestId('system-version-info')).toContainText('v1.0.0');
  });
});
