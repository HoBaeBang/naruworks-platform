import { expect } from '@playwright/test';

export async function devices(browser, url, input, sockets, step) {
  const address = url + '/docs/' + input.doc;
  const api = url + '/api/v1';
  const document = api + '/docs/documents/' + input.doc;

  async function device(cookie) {
    const context = await browser.newContext({ locale: 'ko-KR' });
    const [name, value] = cookie.split('=');
    await context.addCookies([{ name, value, url, httpOnly: true, sameSite: 'Lax' }]);
    return context;
  }
  async function session(context) {
    const res = await context.request.get(api + '/auth/session');
    expect(res.status()).toBe(200);
    return {
      id: (await res.json()).sessionId,
      headers: { 'x-csrf-token': res.headers()['x-csrf-token'] },
    };
  }
  const body = (page) => page.locator('.doc-body .ProseMirror').first();
  const saved = (page) => expect(page.locator('output')).toHaveText('저장됨', { timeout: 12000 });
  async function open(context) {
    const page = await context.newPage();
    page.setDefaultTimeout(12000);
    const connections = [];
    page.on('websocket', (ws) => {
      if (ws.url().endsWith('/live')) connections.push(ws);
    });
    await page.goto(address);
    await saved(page);
    await expect.poll(() => connections.length).toBe(1);
    return { page, connections };
  }
  async function denied(page) {
    await expect(page).toHaveURL(address);
    await expect(page.getByRole('alert')).toContainText('문서를 열 수 없습니다', { timeout: 10000 });
    await expect(page.locator('.ProseMirror')).toHaveCount(0);
    await expect(page.getByRole('textbox', { name: '문서 제목' })).toHaveCount(0);
    await expect(page.getByText('복원 ZIP')).toHaveCount(0);
    await expect(page.locator('.doc-applicant')).toHaveCount(0);
  }
  async function save(page, text) {
    const stored = page.waitForResponse((res) => res.url() === document + '/changes');
    await body(page).fill(text);
    expect((await stored).status()).toBe(200);
    await saved(page);
  }

  step('같은 회원의 기기 두 대와 첫 기기의 탭 두 개');
  const first = await device(input.owner);
  const second = await device(input.devices.other);
  const a = await open(first);
  const tab = await open(first);
  const b = await open(second);
  const before = await session(first);
  const other = await session(second);
  expect(before.id !== other.id).toBe(true);

  step('세션 회전 후 기존 구독과 재연결, 문서 저장');
  const refresh = await first.request.post(api + '/auth/session/refresh', { headers: before.headers });
  expect(refresh.status()).toBe(204);
  const rotated = await session(first);
  expect(rotated.id === before.id).toBe(true);
  expect(rotated.headers['x-csrf-token'] !== before.headers['x-csrf-token']).toBe(true);
  sockets[0].destroy();
  await expect.poll(() => a.connections.length, { timeout: 10000 }).toBe(2);
  await saved(a.page);
  await save(a.page, '첫 번째 기기에서 저장');
  for (const { page } of [tab, b])
    await expect(body(page)).toHaveText('첫 번째 기기에서 저장', { timeout: 10000 });
  expect(tab.connections[0].isClosed()).toBe(false);

  step('회원 메뉴 로그아웃 후 동일 기기 편집 종료, 다른 기기 유지');
  // 문서 구독 자체의 차단을 먼저 검증한 뒤 카탈로그의 401 처리도 확인한다.
  const revision = '**/catalog/revision';
  await tab.page.route(revision, (route) => route.abort());
  const logout = a.page.waitForResponse((res) => res.url() === api + '/auth/logout');
  await a.page.getByRole('button', { name: '회원 메뉴' }).click();
  await a.page.getByRole('button', { name: '로그아웃' }).click();
  expect((await logout).status()).toBe(204);
  await expect(a.page).toHaveURL(url + '/login');
  await expect(a.page.locator('.ProseMirror')).toHaveCount(0);
  await denied(tab.page);
  await tab.page.unroute(revision);
  await expect(tab.page.getByText(/세션이 만료/)).toBeVisible();
  await expect(tab.page.locator('header .service, .ProseMirror')).toHaveCount(0);
  await expect.poll(() => a.connections.every((ws) => ws.isClosed())).toBe(true);
  expect(tab.connections[0].isClosed()).toBe(true);
  expect((await first.request.get(api + '/auth/session')).status()).toBe(401);
  expect((await session(second)).id === other.id).toBe(true);
  await save(b.page, '두 번째 기기에서 저장');
  expect(b.connections[0].isClosed()).toBe(false);
  expect(tab.connections.length).toBe(1);

  const admin = await device(input.guest);
  const { headers } = await session(admin);
  async function manage(path, data) {
    const response = await admin.request.put(api + '/admin/' + path, { headers, data });
    expect(response.status()).toBe(200);
  }
  step('관리자 서비스 숨김과 재노출 후 기존 문서 보존');
  const visibility = 'services/' + input.devices.service + '/visibility';
  await b.page.route(revision, (route) => route.abort());
  await manage(visibility, { visible: false });
  await denied(b.page);
  await b.page.unroute(revision);
  await expect(b.page.getByText('접근 권한이 없습니다.')).toBeVisible();
  expect((await second.request.get(document)).status()).toBe(404);
  await manage(visibility, { visible: true });
  await b.page.reload();
  await saved(b.page);
  await expect(body(b.page)).toHaveText('두 번째 기기에서 저장');

  step('관리자 정지 후 열린 편집 종료와 문서 주소에서 재진입 거부');
  await manage('members/' + input.devices.ownerId + '/suspension', { suspended: true });
  await denied(b.page);
  expect(b.connections.at(-1).isClosed()).toBe(true);
  await b.page.reload();
  await denied(b.page);
  const suspended = await second.request.post(api + '/auth/session/refresh', {
    headers: other.headers,
  });
  expect(suspended.status()).toBe(403);
  expect((await suspended.json()).code).toBe('MEMBER_SUSPENDED');
}
