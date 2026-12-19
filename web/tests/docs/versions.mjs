import { expect } from '@playwright/test';

export async function versions(owner, guest, address, step, switchDevice) {
  const button = (name) => owner.getByRole('button', { name, exact: true });
  const panel = owner.getByRole('dialog');
  const preview = panel.getByRole('article');
  const choose = (n) => panel.locator('ol button').nth(5 - n);
  const shot = async (name) => {
    if (process.env.DOCS_PAGE_SHOTS)
      await owner.screenshot({ path: process.env.DOCS_PAGE_SHOTS + '/' + name + '.png' });
  };
  const delayed = async (n) => {
    let release;
    await owner.route(
      '**/versions/*',
      async (route) => {
        const response = await route.fetch();
        release = () => route.fulfill({ response });
      },
      { times: 1 },
    );
    await choose(n).press('Enter');
    await expect.poll(() => Boolean(release)).toBe(true);
    return release;
  };

  step('소유자만 발행 이력 열기');
  await owner.setViewportSize({ width: 1440, height: 960 });
  await owner.goto(address);
  await expect(owner.locator('output')).toHaveText('저장됨');
  await guest.goto(address);
  await expect(guest.locator('output')).toHaveText('저장됨');
  await expect(guest.locator('.version-open')).toHaveCount(0);
  await button('버전 기록').press('Enter');
  await expect(panel.locator('ol button')).toHaveCount(4);
  await expect(choose(5)).toContainText('현재 발행본');
  await expect(choose(5)).toContainText('댓글·제안 변경');
  await expect(choose(4)).toContainText('제목 변경');
  await expect(choose(3)).toContainText('본문·구조 변경 2건');
  await choose(2).press('Enter');
  await expect(preview).toContainText('목요일에 회의를 시작합니다.');
  await expect(preview).toContainText('<b>일정 확인</b>');
  await expect(
    preview.locator('p b, a, img, [contenteditable], textarea, input, iframe'),
  ).toHaveCount(0);
  await expect(preview).toContainText('촬영');
  await expect(preview).not.toContainText('일정을 확인했습니다.');
  step('다른 버전을 선택하면 늦은 응답은 폐기');
  const release = await delayed(4);
  await choose(3).press('Enter');
  await expect(preview).toContainText('수정 1 · 삭제 1');
  await release();
  await expect(preview).toContainText('버전 3 · 읽기 전용');
  await expect(preview).toContainText('금요일 오후 두 시');
  await expect(preview.locator('.version-mark')).toHaveText('수정');
  await expect(preview).not.toContainText('일정 확인');
  await shot('desktop');
  await owner.keyboard.press('Escape');
  await expect(button('버전 기록')).toBeFocused();
  await expect(owner.locator('.doc-body')).toContainText('금요일 오후 두 시');

  step('모바일 다크 영문에서 키보드로 미리보기와 목록 이동');
  await owner.setViewportSize({ width: 390, height: 844 });
  await button('회원 메뉴').click();
  for (const name of ['어둡게', 'EN']) {
    const changed = owner.waitForResponse('**/api/v1/account/profile');
    await button(name).click();
    expect((await changed).ok()).toBe(true);
  }
  await expect(owner.locator('html')).toHaveAttribute('data-theme', 'dark');
  await expect(owner.locator('output')).toHaveText('Saved');
  await owner.keyboard.press('Escape');
  await button('More document tools').press('Enter');
  await button('Version history').press('Enter');
  await expect(choose(5)).toContainText('Discussion changed');
  await shot('mobile-list');
  await choose(3).press('Enter');
  await expect(preview).toContainText('1 changed · 1 removed');
  await expect(button('Versions')).toBeFocused();
  expect(await panel.evaluate((node) => node.scrollWidth <= node.clientWidth)).toBe(true);
  await shot('mobile');
  await button('Versions').press('Enter');
  await expect(choose(3)).toBeFocused();
  step('미리보기 응답을 기다리는 중 다른 탭에서 세션 교체');
  const stale = await delayed(2);
  await switchDevice();
  await stale();
  await expect(panel).toHaveCount(0);
  await expect(owner.locator('.doc-body')).toHaveCount(0);
}
