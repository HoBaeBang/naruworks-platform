import { expect } from '@playwright/test';

export async function history(page, step, saved) {
  const rows = page.locator('.doc-block');
  const text = (i) => rows.nth(i).locator('.ProseMirror');
  const undo = page.locator('.doc-tools').getByRole('button', { name: '실행 취소', exact: true });
  const redo = page.getByRole('button', { name: '다시 실행', exact: true });
  const shot = async (name) => {
    if (process.env.HISTORY_SHOTS)
      await page.screenshot({
        path: process.env.HISTORY_SHOTS + '/' + name + '.png',
        fullPage: true,
      });
  };
  // 같은 컨텍스트의 탭은 세션 잠금을 공유하므로 독립된 브라우저 컨텍스트에서 경합을 만든다.
  const second = await page
    .context()
    .browser()
    .newContext({ locale: 'ko-KR', storageState: await page.context().storageState() });
  const other = await second.newPage();
  await other.goto(page.url());
  await expect(other.locator('output')).toHaveText('저장됨');
  step('삭제 취소와 하위 블록 복원');
  await expect(undo).toBeEnabled();
  await expect(redo).toBeDisabled();
  await undo.click();
  await saved();
  await expect(rows).toHaveCount(7);
  await expect(rows.nth(3)).toHaveAttribute('data-depth', '1');
  await expect(other.locator('.doc-block')).toHaveCount(7, { timeout: 10000 });
  await text(2).focus();
  await page.keyboard.press('Control+Shift+z');
  await saved();
  await expect(rows).toHaveCount(6);
  await expect(rows.nth(2)).toHaveAttribute('data-depth', '0');
  step('새로고침 후 실행 취소와 다시 실행');
  await undo.click();
  await saved();
  await undo.click();
  await saved();
  await page.reload();
  await saved();
  await expect(rows).toHaveCount(5);
  await expect(redo).toBeEnabled();
  await shot('desktop');
  await page.setViewportSize({ width: 390, height: 844 });
  await page.getByRole('button', { name: '문서 도구 더보기' }).click();
  await shot('mobile');
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await redo.click();
  await saved();
  await expect(rows).toHaveCount(7);
  await undo.click();
  await saved();
  await page.setViewportSize({ width: 1280, height: 720 });
  step('저장 직전 단축키와 새 편집 분기');
  const before = await text(1).textContent();
  await text(1).fill('새로운 목표 🚤');
  await page.keyboard.press('Meta+z');
  await saved();
  await expect(text(1)).toHaveText(before);
  await page.keyboard.press('Control+y');
  await saved();
  await expect(text(1)).toHaveText('새로운 목표 🚤');
  await expect(redo).toBeDisabled();
  step('실행 취소 승인 응답 유실 및 중복 요청');
  const ids = [];
  await page.route('**/blocks', async (route) => {
    ids.push(route.request().postDataJSON().changeId);
    if (ids.length === 1) {
      expect((await route.fetch()).ok()).toBe(true);
      await route.abort('failed');
    } else await route.continue();
  });
  await text(1).focus();
  await page.keyboard.press('Control+z');
  await saved();
  await expect(text(1)).toHaveText(before);
  expect(ids).toHaveLength(2);
  expect(ids[1]).toBe(ids[0]);
  await page.unroute('**/blocks');
  await text(1).fill('회의 노트 공유');
  await saved();
  await expect(redo).toBeDisabled();
  await expect(other.locator('.ProseMirror').nth(1)).toHaveText('회의 노트 공유', {
    timeout: 10000,
  });
  step('실행 취소와 다른 탭의 편집 경합');
  let delayed;
  await page.route('**/blocks', (route) => {
    delayed = route;
  });
  await undo.click();
  await expect.poll(() => !!delayed).toBe(true);
  await other.locator('.ProseMirror').nth(1).fill('다른 탭에서 확정');
  await expect(other.locator('output')).toHaveText('저장됨');
  const denied = await delayed.fetch();
  expect(denied.status()).toBe(409);
  await delayed.fulfill({ response: denied });
  await saved();
  await expect(text(1)).toHaveText('다른 탭에서 확정');
  await expect(text(1)).toHaveAttribute('contenteditable', 'true');
  await expect(page.locator('.history-notice')).toContainText('다른 변경이 먼저 저장');
  await shot('conflict');
  await page.unroute('**/blocks');
  await second.close();
}
