import { expect } from '@playwright/test';

export async function readership(owner, guest, address, file, member, step, switchDevice) {
  const button = (name) => owner.getByRole('button', { name, exact: true });
  const panel = owner.getByRole('dialog');
  const total = panel.locator('.readership-summary strong');
  const counts = panel.locator('dl dd:not([aria-hidden])');
  const path = '**/readership';
  const api = new URL('/api/v1/', address).href;
  const share = api + 'drive/files/' + file + '/shares/' + member;
  const shot = async (name) => {
    expect(await panel.evaluate((node) => node.scrollWidth <= node.clientWidth)).toBe(true);
    if (process.env.DOCS_PAGE_SHOTS)
      await owner.screenshot({ path: process.env.DOCS_PAGE_SHOTS + '/' + name + '.png' });
  };
  const delayed = async (trigger) => {
    let release;
    await owner.route(
      path,
      async (route) => {
        const response = await route.fetch();
        expect(response.ok()).toBe(true);
        release = () => route.fulfill({ response });
      },
      { times: 1 },
    );
    await trigger.press('Enter');
    await expect.poll(() => Boolean(release)).toBe(true);
    return release;
  };

  step('소유자 전용 조회 분석과 다른 기기의 실제 열기');
  await owner.setViewportSize({ width: 1440, height: 960 });
  await owner.goto(address);
  await expect(owner.locator('output')).toHaveText('저장됨');
  const open = button('문서 조회 분석');
  const refresh = button('조회 분석 새로고침');
  await open.press('Enter');
  await expect(panel).toContainText('현재 원문을 열 수 있는 공유 회원');
  await expect(panel).toContainText('화면용 보기');
  await expect(total).toHaveText('4명');
  await expect(counts).toHaveText(['0명', '1명', '2명']);
  await guest.goto(address);
  await expect(guest.locator('output')).toHaveText('저장됨');
  await expect(guest.locator('.readership-open')).toHaveCount(0);
  await refresh.press('Enter');
  await expect(counts).toHaveText(['1명', '2명', '3명']);
  await shot('desktop');
  await guest.reload();
  await expect(guest.locator('output')).toHaveText('저장됨');
  await refresh.press('Enter');
  await expect(counts).toHaveText(['1명', '2명', '3명']);

  step('조회 실패 시 수치를 지우고 키보드 재시도');
  await owner.route(path, (route) => route.abort('failed'), { times: 1 });
  await refresh.press('Enter');
  await expect(button('다시 시도')).toBeVisible();
  await expect(counts).toHaveCount(0);
  await button('다시 시도').press('Enter');
  await expect(counts).toHaveText(['1명', '2명', '3명']);

  step('응답 대기 중 공유 회수, 재공유 후 다시 연 기록만 반영');
  const session = await owner.request.get(api + 'auth/session');
  const headers = { 'x-csrf-token': session.headers()['x-csrf-token'] };
  const release = await delayed(refresh);
  expect((await owner.request.delete(share, { headers })).status()).toBe(204);
  await release();
  await expect(total).toHaveText('3명');
  await expect(counts).toHaveText(['0명', '1명', '2명']);
  expect(
    (
      await owner.request.put(share, { headers, data: { role: 'edit', downloadAllowed: true } })
    ).ok(),
  ).toBe(true);
  await refresh.press('Enter');
  await expect(total).toHaveText('4명');
  await expect(counts).toHaveText(['0명', '1명', '2명']);
  const older = await delayed(refresh);
  await guest.goto(address);
  await expect(guest.locator('output')).toHaveText('저장됨');
  await refresh.press('Enter');
  await expect(counts).toHaveText(['1명', '2명', '3명']);
  await older();
  await expect(counts).toHaveText(['1명', '2명', '3명']);
  await owner.keyboard.press('Escape');
  await expect(open).toBeFocused();

  step('영문 모바일 다크와 닫은 뒤 지연 응답 폐기');
  await owner.setViewportSize({ width: 390, height: 844 });
  await button('회원 메뉴').click();
  for (const name of ['어둡게', 'EN']) {
    const changed = owner.waitForResponse('**/api/v1/account/profile');
    await button(name).click();
    expect((await changed).ok()).toBe(true);
  }
  await expect(owner.locator('html')).toHaveAttribute('data-theme', 'dark');
  await owner.keyboard.press('Escape');
  await button('More document tools').press('Enter');
  const english = button('Document readership');
  const dismissed = await delayed(english);
  await owner.keyboard.press('Escape');
  await dismissed();
  await expect(panel).toHaveCount(0);
  await english.press('Enter');
  await expect(total).toHaveText('4');
  await expect(counts).toHaveText(['1', '2', '3']);
  await expect(panel).toContainText('The periods overlap.');
  await shot('mobile');
  step('같은 회원의 다른 기기 세션으로 바뀌면 수치를 폐기');
  const stale = await delayed(button('Refresh readership'));
  await switchDevice();
  await stale();
  await expect(panel).toHaveCount(0);
  await expect(owner.locator('.doc-body')).toHaveCount(0);
}
