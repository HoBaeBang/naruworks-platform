import { expect } from '@playwright/test';

export async function selection(page, step, saved) {
  const rows = page.locator('.doc-block');
  const handle = (n) => rows.nth(n).locator('.block-handle');
  const action = (name) => page.getByRole('button', { name, exact: true });
  const bar = page.locator('.selection-bar');
  const menu = async (n) => {
    await handle(n).click();
    await page.getByRole('menuitem', { name: '여러 블록 선택' }).click();
  };
  const shot = async (name) => {
    if (process.env.SELECTION_SHOTS)
      await page.screenshot({
        path: process.env.SELECTION_SHOTS + '/' + name + '.png',
        fullPage: true,
      });
  };
  step('블록 선택과 키보드 범위 확장');
  await rows.nth(3).locator('.ProseMirror').fill('회의 기록 양식 정리');
  await saved();
  await rows.nth(4).locator('.ProseMirror').fill('금요일까지 초안 공유');
  await saved();
  await menu(3);
  await page.keyboard.press('Shift+ArrowDown');
  await expect(bar).toContainText('2개 선택');
  await expect(action('선택 블록 아래로 이동')).toBeDisabled();
  await page.keyboard.press('Tab');
  await expect(action('선택 블록 위로 이동')).toBeFocused();
  await shot('desktop');
  await page.keyboard.press('Shift+Tab');
  await expect(handle(3)).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(bar).toHaveCount(0);
  step('다중 이동과 두 탭 순서 동기화');
  const other = await page.context().newPage();
  await other.goto(page.url());
  await expect(other.locator('output')).toHaveText('저장됨');
  await handle(3).click({ modifiers: ['Shift'] });
  await handle(4).click({ modifiers: ['Shift'] });
  await action('선택 블록 위로 이동').click();
  await saved();
  await expect(rows.nth(2).locator('.ProseMirror')).toHaveText('회의 기록 양식 정리');
  await expect(other.locator('.ProseMirror').nth(3)).toHaveText('금요일까지 초안 공유', {
    timeout: 10000,
  });
  step('모바일 비연속 선택 및 복제');
  await page.setViewportSize({ width: 390, height: 844 });
  await menu(1);
  await handle(3).click();
  await expect(bar).toContainText('2개 선택');
  await shot('mobile');
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await action('선택 블록 복제').click();
  await saved();
  await expect(rows).toHaveCount(7);
  await expect(rows.nth(4).locator('.ProseMirror')).toHaveText('첫 문서를 팀과 함께 완성합니다.');
  await expect(rows.nth(5).locator('.ProseMirror')).toHaveText('금요일까지 초안 공유');
  step('전체 삭제 차단, 삭제 취소와 확정');
  await menu(0);
  await handle(6).click({ modifiers: ['Shift'] });
  await expect(action('선택 블록 삭제')).toBeDisabled();
  await action('선택 해제').click();
  await menu(4);
  await handle(5).click();
  await action('선택 블록 삭제').click();
  await action('삭제 취소').click();
  await expect(rows).toHaveCount(7);
  await action('선택 블록 삭제').click();
  await action('삭제 확인').click();
  await saved();
  await expect(rows).toHaveCount(5);
  await page.setViewportSize({ width: 1280, height: 720 });
  await page.reload();
  await saved();
  await expect(rows).toHaveCount(5);
  await expect(rows.nth(4)).toHaveAttribute('data-kind', 'quote');
  await expect(other.locator('.doc-block')).toHaveCount(5, { timeout: 10000 });
  step('원격 구조 변경 시 이전 선택 해제');
  await menu(1);
  await handle(2).click();
  await other.locator('.block-handle').nth(1).click();
  await other.getByRole('menuitem', { name: '아래로 이동' }).click();
  await expect(bar).toHaveCount(0, { timeout: 10000 });
  await expect(rows.nth(1).locator('.ProseMirror')).toHaveText('회의 기록 양식 정리');
  await other.close();
}
