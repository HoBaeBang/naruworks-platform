import { expect } from '@playwright/test';

export async function publicReading(owner, editor, browser, address, step, switchDevice) {
  // 합성 링크는 시험 페이지 메모리 안에서만 복사한다.
  await owner.addInitScript(() => {
    let value;
    Object.defineProperty(navigator, 'clipboard', {
      value: {
        writeText: async (text) => {
          value = text;
        },
        readText: async () => value,
      },
    });
  });
  const button = (page, name) => page.getByRole('button', { name, exact: true });
  const modal = owner.getByRole('dialog');
  const control = (name) => button(modal, name);
  const box = modal.getByRole('checkbox');
  const status = modal.locator('.reading-state strong');
  const first = '첫눈이 내리는 날 전시를 엽니다.';
  const changed = '관람은 토요일부터 가능합니다.';
  const copy = async () => {
    await control('링크 복사').press('Enter');
    await expect(modal.getByRole('status')).toHaveText('링크를 복사했습니다.');
    const url = await owner.evaluate(() => navigator.clipboard.readText());
    expect(
      Boolean(
        url &&
        new URL(url).pathname === '/read' &&
        !new URL(url).search &&
        new URL(url).hash.length === 44,
      ),
    ).toBe(true);
    expect((await modal.textContent()).includes(url)).toBe(false);
    return url;
  };
  const consent = async (name) => {
    await expect(control(name)).toBeDisabled();
    await box.press('Space');
    await control(name).press('Enter');
    await expect(status).toHaveText('공개 중');
    await expect(box).not.toBeChecked();
  };
  const shot = async (target, name) => {
    if (process.env.DOCS_PAGE_SHOTS)
      await target.screenshot({ path: process.env.DOCS_PAGE_SHOTS + '/' + name + '.png' });
  };
  step('소유자만 공개할 본문을 확인하고 발급');
  await owner.setViewportSize({ width: 1440, height: 960 });
  await Promise.all([owner, editor].map((page) => page.goto(address)));
  for (const page of [owner, editor]) await expect(page.locator('output')).toHaveText('저장됨');
  await expect(editor.locator('.reading-open')).toHaveCount(0);
  const open = button(owner, '공개 읽기 링크');
  await open.press('Enter');
  await expect(status).toHaveText('비공개');
  const preview = modal.getByRole('article');
  await expect(preview.locator('p')).toHaveCount(2);
  await expect(preview).toContainText(first);
  await expect(preview).not.toContainText('내부');
  await expect(preview).not.toContainText('비공개');
  await expect(control('공개 링크 만들기')).toBeDisabled();
  await box.press('Space');
  await shot(modal, 'owner');
  await control('공개 링크 만들기').press('Enter');
  await expect(status).toHaveText('공개 중');
  const link = await copy();

  step('비회원 전용 화면은 원문 주소·쿠키·리퍼러·외부 요청 없이 확인');
  const context = await browser.newContext({
    locale: 'ko-KR',
    colorScheme: 'dark',
    viewport: { width: 390, height: 844 },
  });
  const reader = await context.newPage();
  const endpoint = '**/api/v1/public/reading';
  let exposed = false;
  const inspect = async (route) => {
    const request = route.request();
    const url = new URL(request.url());
    const headers = await request.allHeaders();
    if (
      url.origin !== new URL(address).origin ||
      url.href.includes(new URL(link).hash.slice(1)) ||
      (url.pathname.startsWith('/api/') &&
        (url.pathname !== '/api/v1/public/reading' ||
          url.search ||
          headers.cookie ||
          headers.referer))
    )
      exposed = true;
    if (url.origin !== new URL(address).origin) return route.abort();
    await route.continue();
  };
  await context.route('**/*', inspect);
  await reader.goto(link);
  await expect(reader.locator('article')).toContainText(first);
  await expect(reader.locator('article p')).toHaveCount(2);
  await expect(
    reader.locator('article a, form, [contenteditable], iframe, article img'),
  ).toHaveCount(0);
  await expect(reader.locator('html')).toHaveAttribute('data-theme', 'dark');
  await button(reader, 'EN').press('Enter');
  await expect(reader.locator('article')).toContainText('View only');
  expect(await reader.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(
    true,
  );
  await expect(reader.locator('footer')).toBeVisible();
  const controls = reader.locator('header a');
  await expect(controls).toHaveCount(4);
  for (const entry of await controls.all()) await expect(entry).toHaveAttribute('href', '/login');
  await shot(reader, 'mobile');
  step('로고와 로그인은 공개 키를 복사하거나 저장하지 않고 로그인으로 이동');
  for (const selector of ['.brand', '.drive-btn']) {
    const visitor = await browser.newContext({ locale: 'ko-KR' });
    const page = await visitor.newPage();
    await page.goto(link);
    await page.locator('header ' + selector).press('Enter');
    await expect(page.locator('.login')).toBeVisible();
    expect(page.url() === new URL('/login', address).href).toBe(true);
    expect(
      await page.evaluate(
        (secret) =>
          !JSON.stringify([
            history.state,
            localStorage,
            sessionStorage,
            document.documentElement.innerHTML,
          ]).includes(secret),
        new URL(link).hash.slice(1),
      ),
    ).toBe(true);
    await visitor.close();
  }
  expect(exposed).toBe(false);

  step('공유 편집이 먼저 승인되면 기존 화면과 지연 중인 화면 모두 공개 차단');
  const late = await context.newPage();
  let release;
  await late.route(
    endpoint,
    async (route) => {
      const response = await route.fetch();
      release = () => route.fulfill({ response });
    },
    { times: 1 },
  );
  await late.goto(link);
  await expect.poll(() => Boolean(release)).toBe(true);
  await editor.locator('.doc-body .ProseMirror').first().fill(changed);
  await expect(owner.locator('.doc-body')).toContainText(changed);
  await release();
  await expect(late.locator('[role=status] h1')).toBeVisible();
  await expect(late.locator('article')).toHaveCount(0);
  await expect(reader.locator('article')).toHaveCount(0, { timeout: 12000 });
  await expect(reader.locator('[role=status] h1')).toBeVisible();
  await expect(status).toHaveText('변경으로 공개 중단', { timeout: 12000 });
  await expect(preview).toContainText(changed);
  await expect(control('링크 복사')).toHaveCount(0);
  await consent('새 링크로 교체');
  const second = await copy();
  expect(link !== second).toBe(true);
  await reader.goto(second);
  await expect(reader.locator('article')).toContainText(changed);
  await late.reload();
  await expect(late.locator('[role=status] h1')).toBeVisible();
  await consent('새 링크로 교체');
  const third = await copy();
  expect(third !== second).toBe(true);
  await expect(reader.locator('article')).toHaveCount(0, { timeout: 12000 });
  await reader.goto(third);
  await expect(reader.locator('article')).toContainText(changed);
  await control('링크 끄고 회수').press('Enter');
  await expect(status).toHaveText('비공개');
  await expect(reader.locator('article')).toHaveCount(0, { timeout: 12000 });
  await expect(reader.locator('[role=status] h1')).toBeVisible();
  expect(exposed).toBe(false);
  await expect(reader.locator('header')).toHaveCount(0);
  await expect(reader.locator('footer')).toBeVisible();
  await button(reader, '한국어').press('Enter');
  await expect(reader.locator('[role=status] h1')).toHaveText('이 링크를 열 수 없습니다.');
  await shot(reader, 'blocked');
  await context.close();
  await owner.keyboard.press('Escape');
  await expect(open).toBeFocused();

  step('검토 대기 중 세션 전환 시 내용 폐기');
  let resume;
  await owner.route(
    '**/reading-link',
    async (route) => {
      const response = await route.fetch();
      resume = () => route.fulfill({ response });
    },
    { times: 1 },
  );
  await open.press('Enter');
  await expect.poll(() => Boolean(resume)).toBe(true);
  await switchDevice();
  await resume();
  await expect(modal).toHaveCount(0);
  await expect(owner.locator('.doc-body')).toHaveCount(0);
}
