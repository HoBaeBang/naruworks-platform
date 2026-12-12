import { test, expect, type Page } from '@playwright/test';

async function setup(page: Page) {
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
    if (path === 'catalog/categories')
      return route.fulfill({
        json: {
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
      if (state.visible) items.unshift({ id: '2', categoryId: '1', slug: 'litpage', name: 'Litpage' });
      return route.fulfill({ json: { items } });
    }
    return route.fulfill({ status: 404 });
  });
  return state;
}

test('보호 경로의 Google 복귀와 계정 언어 우선 적용', async ({ page }) => {
  const api = await setup(page);
  api.signedIn = false;
  await page.goto('/drive');
  await page.getByRole('button', { name: 'EN', exact: true }).click();
  await page.getByText('Sign in with Google').click();
  await expect(page.getByRole('heading')).toHaveText('나루 드라이브');
  expect(api.redirect).toBe('/drive');
  await page.getByRole('link', { name: '홈으로 돌아가기' }).click();
  await expect(page.getByText('안녕하세요, 하늘님')).toBeVisible();
  await page.goto('/login');
  await expect(page).toHaveURL('/');
});

test('서비스 전환과 카테고리, 숨김 상태 동기화', async ({ page }) => {
  const api = await setup(page);
  await page.goto('/');
  await expect(page.locator('.tiles .service')).toHaveCount(2);
  await expect(page.getByRole('button', { name: /Litpage/ })).toBeDisabled();
  await page.getByRole('button', { name: '서비스 전환' }).click();
  await page.getByText('문서', { exact: true }).click();
  await expect(page.locator('.tiles .service')).toHaveCount(1);
  api.visible = false;
  await page.getByRole('button', { name: '서비스 전환' }).click();
  await expect(page.getByText('Litpage')).toHaveCount(0);
  await expect(page.getByText('문서', { exact: true })).toHaveCount(0);
  await expect(page.locator('.tiles a')).toBeVisible();
  await page.keyboard.press('Escape');
  await page.getByRole('button', { name: '회원 메뉴' }).click();
  await expect(page.getByText('관리', { exact: false })).toHaveCount(0);
});

test('복구 안내와 관리자 메뉴, 화면 설정 저장, 모바일 너비', async ({ page }) => {
  const api = await setup(page);
  api.restored = api.admin = true;
  await page.setViewportSize({ width: 360, height: 800 });
  await page.goto('/');
  await expect(page.getByRole('dialog')).toBeVisible();
  await page.keyboard.press('Escape');
  await page.reload();
  await expect(page.locator('.tiles')).toBeVisible();
  await expect(page.getByRole('dialog')).toHaveCount(0);
  await page.getByRole('button', { name: '회원 메뉴' }).click();
  await expect(page.getByRole('button', { name: /관리/ })).toBeVisible();
  await page.getByText('어둡게', { exact: true }).click();
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
  await page.getByText('EN', { exact: true }).click();
  await expect(page.locator('html')).toHaveAttribute('lang', 'en');
  await page.keyboard.press('Escape');
  await expect(page.locator('.popover')).toHaveCount(0);
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBeTruthy();
});

test('법적 문서는 새 창, 라이선스는 안전한 텍스트와 닫기 동작', async ({ page }) => {
  const api = await setup(page);
  api.signedIn = false;
  await page.goto('/login');
  await page.getByText('오픈소스 라이선스').click();
  await expect(page.getByRole('dialog')).toContainText('<em>안내</em>');
  await expect(page.locator('dialog em')).toHaveCount(0);
  await page.keyboard.press('Escape');
  const link = page.getByText('개인정보처리방침');
  await expect(link).toHaveAttribute('target', '_blank');
  await expect(link).toHaveAttribute('href', '/legal/privacy?lang=ko');
  await page.goto('/legal/privacy?lang=en');
  await expect(page.getByRole('heading')).toHaveText('privacy en');
});

test('세션 회전 후 최신 CSRF로 로그아웃', async ({ page }) => {
  const api = await setup(page);
  await page.clock.install();
  await page.goto('/');
  await expect(page.locator('.tiles')).toBeVisible();
  await page.clock.fastForward(245000);
  await expect.poll(() => api.refresh).toBe(1);
  await page.getByRole('button', { name: '회원 메뉴' }).click();
  await page.getByText('로그아웃').click();
  await expect(page.locator('.google')).toBeVisible();
  expect(api.logout).toBe(true);
});

test('정지 계정은 5분 이내 갱신에서 차단', async ({ page }) => {
  const api = await setup(page);
  await page.clock.install();
  await page.goto('/');
  await expect(page.locator('.tiles')).toBeVisible();
  api.suspended = true;
  await page.clock.fastForward(245000);
  await expect(page.getByRole('alert')).toContainText('정지된 계정');
  await expect(page.locator('.tiles')).toHaveCount(0);
  await page.getByText('로그인 화면으로').click();
  await expect(page.locator('.google')).toBeVisible();
});

test('카탈로그 장애 재시도와 세션 만료', async ({ page }) => {
  const api = await setup(page);
  api.catalogError = 500;
  await page.goto('/');
  await expect(page.getByRole('alert')).toContainText('서비스 목록');
  api.catalogError = 401;
  await page.getByText('다시 시도').click();
  await expect(page.getByText(/세션이 만료/)).toBeVisible();
});

test('로그인 취소 시 재시도할 수 있고 외부 주소를 복귀 경로로 보내지 않는다', async ({ page }) => {
  const api = await setup(page);
  api.signedIn = false;
  await page.route('**/api/v1/auth/google/start?**', (route) =>
    route.fulfill({ status: 303, headers: { Location: '/login' } }),
  );
  await page.goto('/login?returnTo=https%3A%2F%2Fexample.invalid');
  const login = page.locator('.google');
  await expect(login).toHaveAttribute('href', '/api/v1/auth/google/start?returnTo=%2F');
  await login.click();
  await expect(page).toHaveURL('/login');
  await expect(login).toBeVisible();
});
