import { expect } from '@playwright/test';

export async function mentions(page, step) {
  const text = page.locator('.ProseMirror').first();
  const popup = page.getByRole('dialog', { name: '날짜·페이지 멘션' });
  const date = popup.getByLabel('날짜', { exact: true });
  const target = popup.getByRole('button', { name: '출시 준비 회의', exact: true });
  const search = popup.getByRole('searchbox');
  const saved = () => expect(page.locator('output')).toHaveText('저장됨', { timeout: 10000 });
  const button = (name) => page.getByRole('button', { name, exact: true });
  const shot = async (name) => {
    if (process.env.MENTION_SHOTS)
      await page.screenshot({
        path: process.env.MENTION_SHOTS + '/' + name + '.png',
        fullPage: true,
      });
  };
  const menu = async () => {
    await page.locator('.block-handle').first().click();
    await page.getByRole('menuitem', { name: '날짜·페이지 멘션' }).click();
  };
  step('날짜 멘션 삽입과 커서 위치');
  await text.focus();
  await page.keyboard.insertText('최종 검토일은 ');
  await saved();
  await page.keyboard.press('Control+Shift+m');
  await date.fill('2027-01-15');
  await button('날짜 적용').click();
  await expect(text.locator('time')).toHaveAttribute('datetime', '2027-01-15');
  await saved();
  await page.keyboard.insertText('입니다.');
  await page.keyboard.press('Shift+Enter');
  await page.keyboard.insertText('상세 일정은 ');
  await saved();
  await expect(text).toContainText('2027-01-15입니다.');
  step('제목 검색, 권한 변경 후 재선택과 두 탭 반영');
  const other = await page.context().newPage();
  await other.goto(page.url());
  await expect(other.locator('output')).toHaveText('저장됨');
  await menu();
  await search.fill('존재하지 않는 문서');
  await expect(popup).toContainText('연결할 페이지가 없습니다.');
  await search.fill('출시');
  await expect(target).toBeVisible();
  await page.route(
    '**/blocks',
    (r) => r.fulfill({ status: 422, json: { code: 'MENTION_UNAVAILABLE' } }),
    { times: 1 },
  );
  await target.click();
  await expect(popup.getByRole('alert')).toContainText('다시 선택');
  await target.click();
  await expect(text.locator('a[data-page]')).toHaveText('출시 준비 회의');
  await saved();
  await expect(other.locator('a[data-page]')).toHaveText('출시 준비 회의', { timeout: 10000 });
  await page.keyboard.insertText('에서 확인해 주세요.');
  await saved();
  await expect(text).toContainText('출시 준비 회의에서 확인해 주세요.');
  await shot('desktop');
  const opened = page.waitForEvent('popup');
  await text.locator('a[data-page]').click();
  const linked = await opened;
  await expect(linked.getByRole('textbox', { name: '문서 제목' })).toHaveValue('출시 준비 회의');
  await linked.close();
  step('모바일 선택 도구로 멘션 해제와 실행 취소');
  await page.setViewportSize({ width: 390, height: 844 });
  await text.focus();
  await text.locator('time').evaluate((el) => window.getSelection().selectAllChildren(el));
  await page
    .getByRole('group', { name: '선택 서식' })
    .getByRole('button', { name: '날짜·페이지 멘션' })
    .click();
  await expect(date).toHaveValue('2027-01-15');
  await expect(target).toBeVisible();
  expect(await popup.evaluate((el) => el.scrollWidth <= el.clientWidth)).toBe(true);
  await shot('mobile');
  await button('멘션 해제').click();
  await expect(text.locator('time')).toHaveCount(0);
  await expect(text).toContainText('2027-01-15');
  await saved();
  await button('문서 도구 더보기').click();
  await page.locator('.doc-tools').getByRole('button', { name: '실행 취소', exact: true }).click();
  await expect(text.locator('time')).toHaveCount(1);
  await saved();
  await page.reload();
  await saved();
  await expect(text.locator('time')).toHaveText('2027-01-15');
  await expect(text.locator('a[data-page]')).toHaveText('출시 준비 회의');
  await other.close();
  await page.setViewportSize({ width: 1280, height: 720 });
}
