import type { Page } from '@playwright/test';

export async function setup(page: Page) {
  const state = {
    signedIn: true,
    restored: false,
    admin: false,
    visible: true,
    logout: false,
    refresh: 0,
    csrf: crypto.randomUUID(),
    suspended: false,
    catalogError: 0,
    theme: 'light',
    language: 'ko',
    redirect: '',
  };
  await page.route('**/api/v1/**', async (route) => {
    const req = route.request();
    const url = new URL(req.url());
    const path = url.pathname.replace('/api/v1/', '');
    if (path.startsWith('legal/')) {
      const title = path.split('/')[1] + ' ' + url.searchParams.get('lang');
      return route.fulfill({ json: { title, bodyMarkdown: '# ' + title + '\n\n<em>안내</em>' } });
    }
    if (path === 'auth/google/start') {
      state.redirect = url.searchParams.get('returnTo') ?? '';
      state.signedIn = true;
      return route.fulfill({ status: 303, headers: { Location: state.redirect } });
    }
    if (!state.signedIn) return route.fulfill({ status: 401, json: { code: 'AUTH_REQUIRED' } });
    if (path === 'auth/session')
      return route.fulfill({
        headers: { 'X-CSRF-Token': state.csrf },
        json: {
          sessionId: 'session',
          effectiveName: '하늘',
          dataRestored: state.restored,
          isAdmin: state.admin,
          language: state.language,
          theme: state.theme,
        },
      });
    if (req.method() !== 'GET' && req.headers()['x-csrf-token'] !== state.csrf)
      return route.fulfill({ status: 403, json: { code: 'CSRF_REJECTED' } });
    if (path === 'auth/session/refresh' && req.method() === 'POST') {
      state.refresh++;
      if (state.suspended) {
        state.signedIn = false;
        return route.fulfill({ status: 403, json: { code: 'MEMBER_SUSPENDED' } });
      }
      state.csrf = crypto.randomUUID();
      return route.fulfill({ status: 204, headers: { 'X-CSRF-Token': state.csrf } });
    }
    if (path === 'auth/logout' && req.method() === 'POST') {
      state.logout = true;
      state.signedIn = false;
      return route.fulfill({ status: 204 });
    }
    if (path === 'account/profile' && req.method() === 'PATCH') {
      const data = req.postDataJSON();
      state.theme = data.theme ?? state.theme;
      state.language = data.language ?? state.language;
      return route.fulfill({ json: data });
    }
    if (path === 'drive/items')
      return route.fulfill({ json: { items: [], breadcrumbs: [], nextCursor: null } });
    const version = { revision: String(state.visible), sessionId: 'session' };
    if (path === 'catalog/revision') return route.fulfill({ json: version });
    if (path === 'catalog/categories')
      return route.fulfill({
        json: {
          ...version,
          items: [
            { id: '1', name: '문서', sortOrder: 1 },
            { id: '2', name: '저장소', sortOrder: 2 },
          ],
        },
      });
    if (path === 'catalog/services') {
      if (state.catalogError)
        return route.fulfill({ status: state.catalogError, json: { code: 'UNAVAILABLE' } });
      const items = [{ id: '1', categoryId: '2', slug: 'drive', name: '나루 드라이브' }];
      if (state.visible)
        items.unshift({ id: '2', categoryId: '1', slug: 'litpage', name: 'Litpage' });
      return route.fulfill({ json: { ...version, items } });
    }
    return route.fulfill({ status: 404 });
  });
  return state;
}
