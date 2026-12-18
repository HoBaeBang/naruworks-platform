import { expect } from '@playwright/test';

export async function retainedView(owner, guest, mobile, url, step, switchSession, screen) {
  const routeName = screen ? '/screen-view' : '/retained-view';
  const api = url + '/api/v1/';
  const share = (member) => api + 'drive/files/' + screen.file + '/shares/' + member;
  let headers;
  const button = (page, name) => page.getByRole('button', { name, exact: true });
  const name = '겨울 전시 안내';
  let text = '첫눈이 내리는 날 전시를 엽니다.';
  const shared = url + '/drive?tab=shared';
  const open = async (page) => {
    await page.goto(shared);
    await expect(page.locator('.drive-expand')).toHaveCount(0);
    await button(page, name).press('Enter');
  };
  const visible = async (page, shot) => {
    const dialog = page.getByRole('dialog');
    await expect(dialog.locator('article')).toContainText(text);
    await expect(dialog.locator('article p')).toHaveCount(2);
    await expect(dialog).not.toContainText(/전시 일정|내부|비공개|example/);
    await expect(dialog.locator('a, img, textarea, input, [contenteditable]')).toHaveCount(0);
    await expect(dialog.getByRole('button')).toHaveCount(1);
    expect(await dialog.evaluate((node) => node.scrollWidth <= node.clientWidth)).toBe(true);
    await expect(page).toHaveURL(shared);
    if (process.env.DOCS_PAGE_SHOTS)
      await dialog.screenshot({ path: process.env.DOCS_PAGE_SHOTS + '/' + shot + '.png' });
  };

  if (screen) {
    step('소유자가 다운로드 금지 보기 권한 부여');
    const session = await owner.request.get(api + 'auth/session');
    headers = { 'x-csrf-token': session.headers()['x-csrf-token'] };
    expect(
      (
        await owner.request.put(share(screen.guest), {
          headers,
          data: { role: 'view', downloadAllowed: false },
        })
      ).ok(),
    ).toBe(true);
  } else {
    step('소유자가 실제로 탈퇴한 뒤 공유 회원만 보관 문서 열기');
    await owner.goto(url + '/profile');
    await owner.getByRole('link', { name: '계정 설정' }).click();
    await button(owner, '회원 탈퇴').click();
    const [withdrawn] = await Promise.all([
      owner.waitForResponse('**/api/v1/account'),
      button(owner, '탈퇴 확정').click(),
    ]);
    expect(withdrawn.status()).toBe(204);
  }
  const unexpected = [];
  for (const page of [guest, mobile]) {
    page.on('request', (req) => {
      const path = new URL(req.url()).pathname;
      if (
        path.includes('/api/v1/public/') ||
        (path.includes('/docs/documents/') && !path.endsWith(routeName)) ||
        /\/(download|view)$/.test(path)
      )
        unexpected.push(req.method());
    });
  }
  step('키보드, 한국어와 재시도');
  await guest.route('**' + routeName, (route) => route.abort(), { times: 1 });
  await open(guest);
  await guest.getByRole('alert').getByRole('button').press('Enter');
  await visible(guest, 'desktop');
  await guest.keyboard.press('Escape');
  await expect(guest.locator('article.retained-text')).toHaveCount(0);
  await expect(button(guest, name)).toBeFocused();

  step('영어 모바일 다크, 다운로드 금지 회원');
  await mobile.setViewportSize({ width: 390, height: 844 });
  await mobile.goto(shared);
  await button(mobile, name).tap();
  await expect(mobile.locator('html')).toHaveAttribute('data-theme', 'dark');
  await expect(mobile.getByRole('dialog')).toContainText(
    screen ? 'Downloads are disabled' : 'During retention',
  );
  await visible(mobile, 'mobile');

  if (screen) {
    step('소유자 제목 변경과 본문 승인 시 이전 문장 제거');
    const doc = api + 'docs/documents/' + screen.doc;
    const rename = async (expectedTitle, title) => {
      expect(
        (await owner.request.patch(doc, { headers, data: { expectedTitle, title } })).ok(),
      ).toBe(true);
    };
    await rename(name, '새 전시 일정');
    await expect(mobile.getByText(text)).toHaveCount(0, { timeout: 10000 });
    const retry = mobile.getByRole('alert').getByRole('button');
    await retry.tap();
    await expect(mobile.getByRole('dialog')).toContainText('새 전시 일정');
    await rename('새 전시 일정', name);
    const change = {
      blockId: screen.block,
      changeId: crypto.randomUUID(),
      baseSeq: 0,
      text: '토요일부터 개장합니다.',
    };
    expect((await owner.request.post(doc + '/changes', { headers, data: change })).ok()).toBe(true);
    await expect(mobile.getByText(text)).toHaveCount(0, { timeout: 10000 });
    await retry.tap();
    text = change.text;
    await expect(mobile.getByRole('dialog')).toContainText(text);
  }

  step('같은 회원의 다른 세션으로 교체한 뒤 복귀');
  await button(guest, name).press('Enter');
  await expect(guest.locator('article.retained-text')).toContainText(text);
  await switchSession();
  await guest.evaluate(() => window.dispatchEvent(new Event('focus')));
  await expect(guest.getByText(text)).toHaveCount(0);
  await expect(guest.getByRole('dialog')).toHaveCount(0);

  step('다른 기기로부터 지연된 응답과 표시 중 권한 회수');
  let release;
  await guest.route(
    '**' + routeName,
    async (route) => {
      const response = await route.fetch();
      if (response.status() === 200) release = () => route.fulfill({ response });
    },
    { times: 1 },
  );
  await open(guest);
  await expect.poll(() => !!release).toBe(true);
  await guest.evaluate((word) => {
    new MutationObserver(() => {
      if (document.body.innerText.includes(word)) document.body.dataset.exposed = 'yes';
    }).observe(document.body, { childList: true, subtree: true });
  }, text);
  if (screen) {
    for (const member of [screen.guest, screen.mobile]) {
      expect((await owner.request.delete(share(member), { headers })).status()).toBe(204);
    }
  } else {
    const revoked = await owner.request.post(url + '/api/test/revoke-retained');
    expect(revoked.ok()).toBe(true);
  }
  await release();
  await expect(guest.getByRole('alert')).toContainText(screen ? '접근 권한' : '열 수 없습니다');
  await expect(guest.locator('body')).not.toHaveAttribute('data-exposed', 'yes');
  await expect(mobile.getByText(text)).toHaveCount(0, { timeout: 10000 });
  await expect(mobile.getByRole('alert')).toContainText(
    screen ? 'access may have changed' : 'unavailable',
  );
  expect(unexpected).toEqual([]);
}
