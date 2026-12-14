import { pageState, pendingState } from './page-state.mjs';
import { expect } from '@playwright/test';

export async function pages(page, address, step, reader, file, member, editor) {
  const button = (name, scope = page) => scope.getByRole('button', { name, exact: true });
  const link = (name, scope = page) =>
    scope.locator('.doc-tree').getByRole('link', { name, exact: true });
  const saved = (tab = page) => expect(tab.locator('output')).toHaveText('저장됨');
  const dialog = page.getByRole('dialog');
  const body = page.locator('.ProseMirror').first();
  const shot = async (name) => {
    if (process.env.DOCS_PAGE_SHOTS)
      await page.screenshot({
        path: process.env.DOCS_PAGE_SHOTS + '/' + name + '.png',
        fullPage: true,
      });
  };
  const title = async (name, action = '하위 페이지 만들기', tab = page) => {
    const form = tab.getByRole('dialog');
    await button(action, tab).click();
    await form.getByLabel('페이지 제목').fill(name);
    await button(action, form).click();
    await saved(tab);
    await expect(link(name, tab)).toBeVisible();
  };
  step('하위 페이지 만들기와 키보드 탐색');
  await page.setViewportSize({ width: 1360, height: 860 });
  await page.goto(address);
  await saved();
  await page.getByLabel('문서 제목').fill('봄 전시 준비');
  await button('제목 저장').click();
  await expect(button('제목 저장')).toHaveCount(0);
  await body.fill('전시 안내와 자료를 함께 정리합니다.');
  await saved();
  await title('전시장 안내');
  await title('운영 일정');
  await button('봄 전시 준비 접기').press('Enter');
  await expect(link('운영 일정')).toHaveCount(0);
  await button('봄 전시 준비 펼치기').press('Enter');
  await link('전시장 안내').press('Enter');
  await saved();
  await expect(body).toHaveText('');
  const child = page.url();
  expect(child).toContain('/pages/');
  await body.fill('1층 안내 데스크에서 입장권을 확인해 주세요.');
  await saved();
  await title('오시는 길');
  await title('관람 안내', '제목 변경');
  step('형제 페이지 순서 바꾸기와 다른 부모로 이동');
  await button('페이지 이동').click();
  await dialog.getByLabel('순서').selectOption('1');
  await button('페이지 이동', dialog).click();
  await saved();
  await expect(page.locator('.doc-tree a')).toHaveText([
    '봄 전시 준비',
    '운영 일정',
    '관람 안내',
    '오시는 길',
  ]);
  await button('페이지 이동').click();
  await dialog.getByLabel('상위 페이지').selectOption({ index: 1 });
  await button('페이지 이동', dialog).click();
  await saved();
  await expect(page.locator('.doc-path a')).toHaveText(['봄 전시 준비', '운영 일정', '관람 안내']);
  await link('오시는 길').click();
  await saved();
  await body.fill('지하철 3번 출구에서 공원 방향으로 5분 정도 걸어오세요.');
  await saved();
  await page.locator('.doc-path').getByText('관람 안내').click();
  await saved();
  await expect(page).toHaveURL(child);
  await expect(body).toContainText('1층 안내');
  await shot('tree');
  step('읽기 전용 트리와 두 탭에서 전송 대기 중인 하위 본문');
  const guest = await reader();
  await link('관람 안내', guest).click();
  await expect(guest.locator('output')).toHaveText('보기 전용');
  await expect(button('페이지 이동', guest)).toHaveCount(0);
  // 다른 기기의 변경은 동일 브라우저의 세션 저장 잠금을 공유하지 않는다.
  const other = await editor();
  await other.goto(address);
  await saved(other);
  let delayed;
  await page.route('**/changes', (r) => {
    delayed = r;
  });
  await body.fill('미승인 관람 안내');
  await expect.poll(() => Boolean(delayed)).toBe(true);
  await link('봄 전시 준비').click();
  await expect(page).toHaveURL(child);
  await expect(page.getByRole('alert')).toContainText('저장한 뒤');
  await title('자주 묻는 질문', '하위 페이지 만들기', other);
  await delayed.continue();
  await saved();
  await expect(link('자주 묻는 질문')).toBeVisible();
  await expect(body).toHaveText('미승인 관람 안내');
  await expect(guest.locator('.ProseMirror')).toHaveText('미승인 관람 안내');
  await page.unroute('**/changes');
  await pageState(page, guest, other, address, step, shot);
  await title('방문 안내', '제목 변경');
  await expect(link('방문 안내', other)).toBeVisible();
  await expect(other.locator('.ProseMirror').first()).toContainText('전시 안내');
  await expect(guest.locator('.doc-page-title')).toHaveText('방문 안내');
  step('권한 회수 즉시 본문과 경로 제거');
  await pendingState(page, guest, address, file, member);
  const session = await page.request.get(new URL(address).origin + '/api/v1/auth/session');
  const res = await page.request.delete(
    new URL(address).origin + '/api/v1/drive/files/' + file + '/shares/' + member,
    { headers: { 'x-csrf-token': session.headers()['x-csrf-token'] } },
  );
  expect(res.status()).toBe(204);
  await expect(guest.locator('output')).toHaveText('연결 종료', { timeout: 10000 });
  await expect(guest.locator('.doc-tree,.doc-page-title,.doc-path,.ProseMirror')).toHaveCount(0);
  await expect(guest.locator('body')).not.toContainText('회수 전 미승인 본문');
  step('영어와 다크 모드에서 모바일 직접 진입과 재열기');
  await body.fill('안내 데스크는 오전 10시에 문을 엽니다.');
  await saved();
  await button('회원 메뉴').click();
  await button('어둡게').click();
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
  await button('EN').click();
  await expect(page.locator('output')).toHaveText('Saved');
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto(child);
  await expect(page.locator('output')).toHaveText('Saved');
  await expect(body).toHaveText('안내 데스크는 오전 10시에 문을 엽니다.');
  await button('Page tree').click();
  await expect(link('방문 안내')).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await shot('mobile');
  await button('Manage page').click();
  await expect(button('Lock page', dialog)).toBeVisible();
  await expect(button('Archive page', dialog)).toBeVisible();
  await expect(button('Move to trash', dialog)).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(dialog).toHaveCount(0);
}
