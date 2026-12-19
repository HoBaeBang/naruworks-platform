import { expect } from '@playwright/test';

export async function restoreParagraph(owner, guest, address, step) {
  const button = (name) => owner.getByRole('button', { name, exact: true });
  const panel = owner.getByRole('dialog');
  const preview = panel.getByRole('article');
  const line = (page) => page.locator('.doc-body .ProseMirror').first();
  const prior = '목요일에 회의를 시작합니다.';
  const updated = '일요일 오후에 회의를 시작합니다.';
  const versions = panel.locator('ol button');
  const chooseOld = async () => versions.last().press('Enter');
  const inspect = async () => panel.locator('.version-review').first().press('Enter');
  const shot = async (name) => {
    expect(await panel.evaluate((node) => node.scrollWidth <= node.clientWidth)).toBe(true);
    if (process.env.DOCS_PAGE_SHOTS)
      await owner.screenshot({ path: process.env.DOCS_PAGE_SHOTS + '/' + name + '.png' });
  };
  const endpoint = '**/versions/*/paragraphs/*';
  step('미승인 제목이 있는 동안 복원 진입 차단');
  await owner.setViewportSize({ width: 1440, height: 960 });
  await Promise.all([owner, guest].map((page) => page.goto(address)));
  for (const page of [owner, guest]) await expect(page.locator('output')).toHaveText('저장됨');
  await expect(guest.locator('.version-open')).toHaveCount(0);
  const title = owner.locator('form input[value="겨울 전시 준비 회의록"]');
  await title.fill('미승인 제목');
  await button('버전 기록').press('Enter');
  await chooseOld();
  await expect(preview).toContainText('저장·연결 상태');
  await expect(panel.locator('.version-review')).toHaveCount(0);
  await owner.keyboard.press('Escape');
  await owner.locator('form input[value="미승인 제목"]').fill('겨울 전시 준비 회의록');
  await button('버전 기록').press('Enter');
  await chooseOld();
  step('다른 버전으로 바꾸면 검토 응답 폐기');
  let release;
  await owner.route(
    endpoint,
    async (route) => {
      const response = await route.fetch();
      release = () => route.fulfill({ response });
    },
    { times: 1 },
  );
  await inspect();
  await expect.poll(() => Boolean(release)).toBe(true);
  await versions.first().press('Enter');
  await release();
  await expect(preview).toContainText('버전 5');
  await expect(panel.locator('.version-confirm')).toHaveCount(0);
  await chooseOld();
  await panel.locator('.version-review').nth(1).press('Enter');
  await expect(panel.getByRole('alert')).toContainText('문단이 없어졌거나');
  await button('미리보기로 돌아가기').press('Enter');
  await expect(panel.locator('.version-review').nth(1)).toBeFocused();
  step('현재와 과거 본문 검토 중 다른 기기 승인 시 중단');
  await inspect();
  await expect(button('이 문단만 복원')).toBeVisible();
  await expect(panel.locator('.version-restore')).toContainText(prior);
  await shot('desktop');
  let session;
  let stalePosts = 0;
  const watch = (request) => {
    if (request.method() === 'POST' && request.url().includes('/paragraphs/')) stalePosts++;
  };
  owner.on('request', watch);
  await owner.route(
    '**/api/v1/auth/session',
    (route) => {
      session = route;
    },
    { times: 1 },
  );
  await button('이 문단만 복원').press('Enter');
  await expect.poll(() => Boolean(session)).toBe(true);
  await line(guest).fill(updated);
  await expect(line(owner)).toHaveText(updated);
  await session.continue();
  await expect(button('이 문단만 복원')).toHaveCount(0);
  await expect(panel.getByRole('alert')).toBeVisible();
  owner.off('request', watch);
  expect(stalePosts).toBe(0);
  await owner.keyboard.press('Escape');

  step('모바일 다크 영문 키보드로 최신 발행 후 확인');
  await owner.setViewportSize({ width: 390, height: 844 });
  await button('회원 메뉴').click();
  for (const name of ['어둡게', 'EN']) {
    const changed = owner.waitForResponse('**/api/v1/account/profile');
    await button(name).click();
    expect((await changed).ok()).toBe(true);
  }
  await expect(owner.locator('html')).toHaveAttribute('data-theme', 'dark');
  await owner.keyboard.press('Escape');
  await expect(owner.locator('output')).toHaveText('Saved');
  await button('More document tools').press('Enter');
  await button('Version history').press('Enter');
  await expect(versions).toHaveCount(5, { timeout: 12000 });
  await chooseOld();
  await inspect();
  const confirm = button('Restore this paragraph');
  await expect(confirm).toBeVisible();
  await expect(panel.locator('.version-restore')).toContainText(updated);
  await shot('mobile');
  let held;
  await guest.route(
    '**/changes',
    (route) => {
      held = route;
    },
    { times: 1 },
  );
  const draft = '미승인 회의 시각';
  await line(guest).fill(draft);
  await expect.poll(() => Boolean(held)).toBe(true);

  step('같은 확인 요청을 두 번 보내도 한 번만 승인');
  await owner.route(
    endpoint,
    async (route) => {
      expect(route.request().method()).toBe('POST');
      expect((await (await route.fetch()).json()).seq).toBe(4);
      const response = await route.fetch();
      expect((await response.json()).seq).toBe(4);
      await route.fulfill({ response });
    },
    { times: 1 },
  );
  await confirm.press('Enter');
  await expect(panel.getByRole('status')).toContainText('Saved as approval #4');
  await expect(line(owner)).toHaveText(prior);
  step('늦은 공유 편집은 사본에 보존');
  const rejected = await held.fetch();
  expect(rejected.status()).toBe(409);
  await held.fulfill({ response: rejected });
  const copyLink = guest.locator('.doc-conflict').getByRole('link', { name: /사본 열기/ });
  await expect(copyLink).toBeVisible();
  const opened = guest.context().waitForEvent('page');
  await copyLink.press('Enter');
  const copy = await opened;
  await expect(line(copy)).toHaveText(draft);
  await copy.close();
  step('새 발행본과 직전 발행본·과거 버전 재열기');
  await button('Versions').press('Enter');
  await expect(versions).toHaveCount(6, { timeout: 12000 });
  await versions.first().press('Enter');
  await expect(preview).toContainText(prior);
  await button('Versions').press('Enter');
  await versions.nth(1).press('Enter');
  await expect(preview).toContainText(updated);
  await button('Versions').press('Enter');
  await chooseOld();
  await expect(preview).toContainText(prior);
  await owner.keyboard.press('Escape');
  await expect(line(owner)).toHaveText(prior);
}
