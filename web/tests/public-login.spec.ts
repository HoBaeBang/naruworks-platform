import { test, expect, type Page } from '@playwright/test';
import { randomBytes } from 'node:crypto';
import { setup } from './session';

async function prepare(page: Page) {
  const account = await setup(page);
  account.signedIn = false;
  const key = randomBytes(32).toString('base64url');
  const state = { landing: '', leaked: false, cancel: false };
  page.on('request', (request) => {
    const url = new URL(request.url());
    if (!url.pathname.startsWith('/api/v1/public/links/') && request.url().includes(key))
      state.leaked = true;
    if (JSON.stringify(request.headers()).includes(key) || url.search.includes(key))
      state.leaked = true;
  });
  await page.route('**/api/v1/public/links/**', (route) =>
    route.fulfill({
      json: {
        name: '안내.txt',
        sizeBytes: 3,
        mimeType: 'text/plain',
        renderMode: 'text_preview',
        previewText: '안내',
        downloadAllowed: false,
      },
    }),
  );
  // 인증 시도와 결과를 분리해 외부 계정 없이 취소·지연·다른 탭을 재현한다.
  await page.route('**/api/v1/auth/google/start?**', (route) => {
    state.landing = new URL(route.request().url()).searchParams.get('returnTo') ?? '';
    return route.fulfill({
      contentType: 'text/html',
      body: '<a href="/test-callback">Continue</a>',
    });
  });
  await page.route('**/test-callback', (route) => {
    account.signedIn = !state.cancel;
    return route.fulfill({
      status: 303,
      headers: { Location: state.cancel ? '/login' : state.landing },
    });
  });
  await page.goto('/share');
  await page.evaluate((value) => {
    location.hash = value;
  }, key);
  await expect(page.locator('pre')).toHaveText('안내');
  async function start(label: string) {
    await page.locator('header').getByRole('link', { name: label, exact: true }).click();
    await expect(page.locator('.google')).toBeVisible();
    expect(new URL(page.url()).pathname === '/login' && !page.url().includes(key)).toBe(true);
    await page.locator('.google').click();
    await expect(page.getByText('Continue')).toBeVisible();
    expect(/^\/\?shareLogin=[a-f0-9-]{36}$/.test(state.landing)).toBe(true);
    expect(state.leaked).toBe(false);
  }
  const finish = () => page.getByText('Continue').click();
  const restored = () => new URL(page.url()).hash.slice(1) === key;
  return { start, finish, restored, state };
}

for (const name of ['NaruWorks Home', 'Switch apps', 'Categories', 'Sign in']) {
  test('공개 링크의 ' + name + '에서 로그인하면 원래 파일로 한 번만 돌아간다', async ({ page }) => {
    const { start, finish, state, restored } = await prepare(page);
    await page.getByRole('button', { name: 'EN' }).click();
    await start(name);
    await finish();
    await expect(page.locator('pre')).toHaveText('안내');
    expect(restored()).toBe(true);
    await expect(page.locator('html')).toHaveAttribute('lang', 'ko');
    expect(state.leaked).toBe(false);
    expect(
      await page.evaluate(
        () =>
          !sessionStorage.getItem('naru.publicLogin') &&
          !JSON.stringify(localStorage).includes(location.hash.slice(1)),
      ),
    ).toBe(true);
    await page.goto(state.landing);
    await expect(page.locator('.tiles')).toBeVisible();
    expect(restored()).toBe(false);
  });
}

test('취소한 링크의 정보는 일반 로그인에 이어지지 않는다', async ({ page }) => {
  const { start, finish, state } = await prepare(page);
  await start('로그인');
  state.cancel = true;
  await finish();
  await expect(page.locator('.google')).toBeVisible();
  expect(await page.evaluate(() => sessionStorage.getItem('naru.publicLogin') === null)).toBe(true);
  state.cancel = false;
  await page.locator('.google').click();
  await finish();
  await expect(page.locator('.tiles')).toBeVisible();
  expect(state.landing === '/').toBe(true);
});

for (const reason of ['만료', '손상', '불일치']) {
  test('복귀 정보 ' + reason + ' 시 홈으로 안전하게 이동한다', async ({ page }) => {
    const { start, finish } = await prepare(page);
    await start('로그인');
    await page.evaluate((reason) => {
      const slot = 'naru.publicLogin';
      const value = JSON.parse(sessionStorage.getItem(slot)!);
      if (reason === '만료') value.at -= 6 * 60_000;
      if (reason === '손상') value.key = '//example.invalid';
      if (reason === '불일치') value.id = crypto.randomUUID();
      sessionStorage.setItem(slot, JSON.stringify(value));
    }, reason);
    await finish();
    await expect(page.locator('.tiles')).toBeVisible();
    expect(await page.evaluate(() => sessionStorage.getItem('naru.publicLogin') === null)).toBe(
      true,
    );
  });
}

test('같은 복귀 경로를 다른 탭에서 열어도 원본 탭의 공개 링크는 유지된다', async ({ page }) => {
  const { start, finish, state, restored } = await prepare(page);
  await start('로그인');
  const other = await page.context().newPage();
  await setup(other);
  await other.goto(state.landing);
  await expect(other.locator('.tiles')).toBeVisible();
  await finish();
  await expect(page.locator('pre')).toHaveText('안내');
  expect(restored()).toBe(true);
});

test('성공 경로에 도착해도 정지된 계정은 안내 화면만 표시한다', async ({ page }) => {
  const { start, finish, restored } = await prepare(page);
  await start('로그인');
  await page.route('**/api/v1/auth/session', (route) =>
    route.fulfill({ status: 403, json: { code: 'MEMBER_SUSPENDED' } }),
  );
  await finish();
  await expect(page.getByRole('alert')).toContainText('정지된 계정');
  expect(restored()).toBe(false);
  expect(await page.evaluate(() => sessionStorage.getItem('naru.publicLogin') === null)).toBe(true);
});

test('직접 입력한 공개 링크 조각은 일반 로그인 요청에 전달하지 않는다', async ({ page }) => {
  const api = await setup(page);
  api.signedIn = false;
  await page.goto('/login?returnTo=' + encodeURIComponent('/share#invalid'));
  await expect(page.locator('.google')).toHaveAttribute(
    'href',
    '/api/v1/auth/google/start?returnTo=%2F',
  );
});

test('회원 폼은 로그인 후에만 열고 인증 요청에는 게시 주소를 보내지 않는다', async ({ page }) => {
  const account = await setup(page);
  account.signedIn = false;
  const publication = crypto.randomUUID();
  let reads = 0;
  let leaked = false;
  page.on('request', (req) => {
    const url = new URL(req.url());
    if (
      url.pathname.startsWith('/api/v1/auth/') &&
      (req.url() + JSON.stringify(req.headers())).includes(publication)
    )
      leaked = true;
  });
  await page.route('**/api/v1/catalog/services', (route) =>
    route.fulfill({
      json: {
        revision: 'true',
        sessionId: 'session',
        items: [{ id: '2', categoryId: '1', slug: 'naru-docs', name: '나루닥스' }],
      },
    }),
  );
  await page.route('**/api/v1/docs/forms/*', (route) => {
    reads++;
    return route.fulfill({
      json: {
        title: '참가 신청',
        description: '',
        version: crypto.randomUUID(),
        questions: [{ kind: 'title', required: true, label: '신청자', options: [] }],
      },
    });
  });
  await page.goto('/docs/forms#' + publication);
  await expect(page.locator('.google')).toBeVisible();
  expect(reads).toBe(0);
  await page.locator('.google').click();
  await expect(page.getByLabel('신청자')).toBeVisible();
  expect(new URL(page.url()).hash.slice(1) === publication).toBe(true);
  expect(leaked).toBe(false);
  expect(await page.evaluate(() => sessionStorage.getItem('naru.publicLogin') === null)).toBe(true);
});

for (const label of ['NaruWorks Home', 'Switch apps', 'Categories', 'Sign in']) {
  test('비회원 폼에서 ' + label + ' 클릭 후 암호화한 주소로 한 번만 복귀한다', async ({ page }) => {
    const account = await setup(page);
    account.signedIn = false;
    const key = randomBytes(32).toString('base64url');
    const version = crypto.randomUUID();
    let destination = '';
    let leaked = false;
    page.on('request', (req) => {
      if (req.url().includes(key) || req.headers().referer?.includes(key)) leaked = true;
    });
    await page.route('**/api/v1/public/forms', (route) =>
      route.fulfill({
        json: {
          version,
          title: '사전 예약',
          description: '',
          questions: [{ kind: 'title', required: true, label: '이름', options: [] }],
        },
      }),
    );
    await page.route('**/api/v1/auth/google/start?**', (route) => {
      destination = new URL(route.request().url()).searchParams.get('returnTo') ?? '';
      return route.fulfill({ contentType: 'text/html', body: '<a href="/callback">Continue</a>' });
    });
    await page.route('**/callback', (route) => {
      account.signedIn = true;
      return route.fulfill({ status: 303, headers: { Location: destination } });
    });
    await page.goto('/forms#' + key);
    await page.getByRole('button', { name: 'EN' }).click();
    await page.locator('header').getByRole('link', { name: label, exact: true }).click();
    await expect(page.locator('.google')).toBeVisible();
    await page.locator('.google').click();
    await expect(page.getByText('Continue')).toBeVisible();
    expect(
      await page.evaluate((value) => !JSON.stringify(sessionStorage).includes(value), key),
    ).toBe(true);
    expect(leaked).toBe(false);
    await page.getByText('Continue').click();
    await expect(page.getByText('비회원 응답', { exact: true })).toBeVisible();
    expect(new URL(page.url()).hash.slice(1) === key).toBe(true);
    expect(await page.evaluate(() => !sessionStorage.getItem('naru.publicLogin'))).toBe(true);
  });
}
