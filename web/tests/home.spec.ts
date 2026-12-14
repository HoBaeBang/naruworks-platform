import { test, expect } from '@playwright/test';
import { setup } from './session';

test('보호 경로의 Google 복귀와 계정 언어 우선 적용', async ({ page }) => {
  const api = await setup(page);
  api.signedIn = false;
  await page.goto('/drive');
  await page.getByRole('button', { name: 'EN', exact: true }).click();
  await page.getByText('Sign in with Google').click();
  await expect(page.getByRole('heading')).toHaveText('내 드라이브');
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
  await expect(page.getByRole('link', { name: /관리/ })).toBeVisible();
  await page.getByText('어둡게', { exact: true }).click();
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
  await page.getByText('EN', { exact: true }).click();
  await expect(page.locator('html')).toHaveAttribute('lang', 'en');
  await page.keyboard.press('Escape');
  await expect(page.locator('.popover')).toHaveCount(0);
  expect(
    await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth),
  ).toBeTruthy();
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

for (const path of ['/login', '/login/blocked']) {
  test(`${path} 라이선스 창을 키보드로 닫으면 호출 버튼에 초점 복귀`, async ({ page }) => {
    const api = await setup(page);
    api.signedIn = false;
    await page.goto(path);
    const trigger = page.getByRole('button', { name: '오픈소스 라이선스' });
    const dialog = page.getByRole('dialog');
    for (const key of ['Escape', 'Enter']) {
      await trigger.press('Enter');
      await expect(dialog.getByRole('button', { name: '닫기' })).toBeFocused();
      await page.keyboard.press(key);
      await expect(dialog).toHaveCount(0);
      await expect(trigger).toBeFocused();
    }
  });
}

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

test('정지 로그인 안내에서 한·영 전환과 키보드 복귀, 모바일과 새로고침', async ({ page }) => {
  const api = await setup(page);
  api.signedIn = false;
  await page.route('**/api/v1/auth/google/start?**', (route) =>
    route.fulfill({ status: 303, headers: { Location: '/login/blocked' } }),
  );
  await page.setViewportSize({ width: 360, height: 800 });
  await page.goto('/drive');
  await page.getByRole('link', { name: 'Google로 로그인' }).click();
  await expect(page).toHaveURL('/login/blocked');
  await expect(page.getByRole('alert')).toContainText('정지된 계정');
  await expect(page.getByRole('banner')).toHaveCount(0);
  await expect(page.getByRole('contentinfo')).toBeVisible();
  await page.getByRole('button', { name: 'EN', exact: true }).press('Enter');
  await expect(page.getByRole('alert')).toContainText('suspended');
  await page.reload();
  await expect(page.getByRole('alert')).toContainText('suspended');
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await page.getByRole('button', { name: '한국어' }).click();
  await expect(page.getByRole('alert')).toContainText('정지된 계정');
  await page.getByRole('button', { name: 'EN', exact: true }).press('Enter');
  await page.keyboard.press('Tab');
  await expect(page.getByRole('link', { name: 'Back to sign in' })).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(page).toHaveURL('/login');
  await expect(page.getByRole('link', { name: 'Sign in with Google' })).toHaveAttribute(
    'href',
    '/api/v1/auth/google/start?returnTo=%2F',
  );
});

test('열린 세션에서 정지된 회원의 문서 직접 진입은 해당 주소에서 차단한다', async ({ page }) => {
  await setup(page);
  await page.route('**/api/v1/catalog/services', (route) =>
    route.fulfill({
      json: {
        sessionId: 'session',
        revision: 'true',
        items: [{ id: '1', categoryId: '1', slug: 'naru-docs', name: '나루닥스' }],
      },
    }),
  );
  await page.route('**/api/v1/docs/documents/*', (route) =>
    route.fulfill({ status: 403, json: { code: 'MEMBER_SUSPENDED' } }),
  );
  const path = '/docs/' + crypto.randomUUID();
  await page.goto(path);
  await expect(page.getByRole('alert')).toContainText('문서를 열 수 없습니다');
  await expect(page).toHaveURL(path);
  await expect(page.locator('[contenteditable="true"]')).toHaveCount(0);
  await expect(page.getByRole('link', { name: '로그인 화면으로' })).toHaveCount(0);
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

test('버전이 달라진 경우에만 목록을 읽고 두 버전이 일치해야 폴더 입력을 유지한 채 갱신한다', async ({
  page,
}) => {
  const api = await setup(page);
  let lists = 0;
  page.on('request', (request) => {
    if (/\/catalog\/(services|categories)$/.test(new URL(request.url()).pathname)) lists++;
  });
  await page.goto('/drive');
  await page.getByText('새 폴더').click();
  const input = page.getByRole('textbox');
  await input.fill('검토 중');
  const tile = page.locator('.drive-sidebar').getByText('Litpage');
  await expect(tile).toHaveCount(1);
  const initial = lists;
  await page.waitForResponse('**/catalog/revision');
  await page.waitForResponse('**/catalog/revision');
  expect(lists).toBe(initial);

  // 하나의 목록만 변경 직전 스냅샷을 반환한다.
  await page.route('**/catalog/categories?poll=true', (route) => route.fulfill({
    json: { sessionId: 'session', revision: 'true', items: [] },
  }), { times: 1 });
  api.visible = false;
  await page.waitForResponse('**/catalog/services?poll=true');
  // 재시도 응답을 보내기 전에 이전 화면을 검사한다.
  await page.route('**/catalog/revision', async (route) => {
    await expect(input).toHaveValue('검토 중');
    await expect(tile).toHaveCount(1);
    await route.fallback();
  }, { times: 1 });
  await page.waitForResponse('**/catalog/revision');
  await expect(tile).toHaveCount(0);
  await expect(input).toHaveValue('검토 중');
  expect(lists).toBe(initial + 4);
});

test('늦게 돌아온 인증 오류는 최신 메뉴를 덮어쓰지 않고 현재 세션 종료 시 이전 메뉴를 지운다', async ({
  page,
}) => {
  const api = await setup(page);
  await page.goto('/');
  await expect(page.locator('.tiles')).toBeVisible();
  let release!: () => void;
  const delay = new Promise<void>((resolve) => { release = resolve; });
  await page.route('**/catalog/revision', async (route) => {
    await delay;
    await route.fulfill({ status: 401, json: { code: 'AUTH_REQUIRED' } });
  }, { times: 1 });
  await page.waitForRequest('**/catalog/revision');
  api.visible = false;
  await page.getByRole('button', { name: '서비스 전환' }).click();
  await expect(page.getByText('Litpage')).toHaveCount(0);
  release();
  await page.waitForResponse('**/catalog/revision');
  await expect(page.locator('.tiles a')).toBeVisible();
  api.signedIn = false;
  await expect(page.getByText(/세션이 만료/)).toBeVisible();
  await expect(page.locator('.tiles, .popover')).toHaveCount(0);
});

test('권한 거절 뒤 503이 이어지면 이전 목록과 입력을 숨기고 재승인 후 새로 연다', async ({
  page,
}) => {
  const api = await setup(page);
  await page.goto('/drive');
  await page.getByText('새 폴더').click();
  await page.getByRole('textbox').fill('이전 세션 입력');
  let status = 403;
  await page.route('**/catalog/revision', (route) =>
    route.fulfill({ status, json: { code: 'UNAVAILABLE' } }),
  );
  const blocked = page.getByText('접근 권한이 없습니다.');
  await expect(blocked).toBeVisible();
  await expect(page.locator('.drive-sidebar, .popover .service, [role=dialog]')).toHaveCount(0);
  status = 503;
  await page.waitForResponse('**/catalog/revision');
  await page.waitForRequest('**/catalog/revision');
  await expect(blocked).toBeVisible();
  await expect(page.locator('.drive-sidebar, [role=dialog]')).toHaveCount(0);
  api.visible = false;
  await page.unroute('**/catalog/revision');
  await expect(page.locator('.drive-sidebar')).toBeVisible();
  await expect(page.getByText('Litpage')).toHaveCount(0);
  await expect(page.getByRole('dialog')).toHaveCount(0);
});
