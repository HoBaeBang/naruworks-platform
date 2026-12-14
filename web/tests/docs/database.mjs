import { expect } from '@playwright/test';

export async function database(page, address, step, reader) {
  const saved = () => expect(page.locator('output')).toHaveText('저장됨');
  const button = (name, scope = page) => scope.getByRole('button', { name, exact: true });
  const link = (name, scope = page) => scope.getByRole('link', { name, exact: true });
  const table = page.getByRole('table', { name: '데이터베이스' });
  const dialog = page.getByRole('dialog');
  const submit = async (action, field, title) => {
    await button(action).press('Enter');
    await dialog.getByLabel(field).fill(title);
    await button(action, dialog).click();
    await saved();
  };
  const shot = async (name) => {
    if (process.env.DOCS_PAGE_SHOTS)
      await page.screenshot({ path: process.env.DOCS_PAGE_SHOTS + '/' + name + '.png' });
  };
  step('전체 페이지 데이터베이스 생성과 빈 제목 열');
  await page.setViewportSize({ width: 1380, height: 840 });
  await page.goto(address);
  await saved();
  await submit('데이터베이스 만들기', '데이터베이스 이름', '전시 준비');
  await link('전시 준비', page.locator('.doc-tree')).click();
  await saved();
  await expect(page.locator('.ProseMirror')).toBeHidden();
  await expect(table.getByRole('columnheader')).toHaveText('제목');
  await expect(button('하위 페이지 만들기')).toHaveCount(0);
  await expect(button('페이지 복제')).toHaveCount(0);
  const source = page.url();
  step('첫 행 추가와 본문 저장');
  const attempts = [];
  await page.route('**/blocks', async (route) => {
    const request = route.request().postDataJSON();
    attempts.push(request.changeId);
    if (attempts.length === 1) {
      const result = await route.fetch();
      expect(result.ok()).toBe(true);
      await route.abort('failed');
    } else await route.continue();
  });
  await submit('행 추가', '행 제목', '안내문');
  await expect.poll(() => attempts.length).toBe(2);
  expect(new Set(attempts).size).toBe(1);
  await page.unroute('**/blocks');
  await expect(table.getByRole('link')).toHaveCount(1);
  await link('안내문', table).press('Enter');
  await saved();
  await expect(button('페이지 이동')).toHaveCount(0);
  await expect(button('페이지 복제')).toHaveCount(0);
  const body = page.locator('.ProseMirror').first();
  await body.fill('전시장은 오전 10시에 문을 엽니다.');
  await saved();
  await submit('제목 변경', '페이지 제목', '관람 안내');
  await page.reload();
  await saved();
  await expect(page.locator('.doc-page-title')).toHaveText('관람 안내');
  await expect(body).toHaveText('전시장은 오전 10시에 문을 엽니다.');
  await shot('database-row');
  await link('전시 준비', page.locator('.doc-path')).click();
  await saved();
  await expect(page).toHaveURL(source);
  await submit('행 추가', '행 제목', '작품 배치');
  await expect(table.getByRole('link')).toHaveText(['관람 안내', '작품 배치']);
  await shot('database');
  step('열람자에게 행 편집 숨김과 좁은 화면 재열기');
  const guest = await reader();
  await guest.goto(source);
  await expect(button('행 추가', guest)).toHaveCount(0);
  await link('관람 안내', guest.getByRole('table')).click();
  await expect(guest.locator('output')).toHaveText('보기 전용');
  await expect(guest.locator('.ProseMirror')).toHaveText('전시장은 오전 10시에 문을 엽니다.');
  await page.setViewportSize({ width: 390, height: 820 });
  await page.reload();
  await saved();
  await expect(table.getByRole('link')).toHaveCount(2);
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await shot('database-mobile');
  await link('관람 안내', table).click();
  await saved();
  await body.fill('토요일에는 오후 8시까지 운영합니다.');
  await saved();
  await expect(guest.locator('.ProseMirror')).toHaveText('토요일에는 오후 8시까지 운영합니다.');
  await page.reload();
  await expect(body).toHaveText('토요일에는 오후 8시까지 운영합니다.');
}
