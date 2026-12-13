import { expect } from '@playwright/test';

export async function nesting(page, step, saved) {
  const rows = page.locator('.doc-block');
  const menu = async (i) => rows.nth(i).locator('.block-handle').click();
  const command = (name) => page.getByRole('menuitem', { name, exact: true });
  const text = (i) => rows.nth(i).locator('.ProseMirror');
  const depth = async (i, n) => expect(rows.nth(i)).toHaveAttribute('data-depth', String(n));
  const press = async (i, key) => {
    await text(i).focus();
    await page.keyboard.press(key);
    await saved();
  };
  const shot = async (name) => {
    if (process.env.NESTING_SHOTS)
      await page.screenshot({
        path: process.env.NESTING_SHOTS + '/' + name + '.png',
        fullPage: true,
      });
  };
  step('최상위 경계 및 들여쓰기');
  await menu(0);
  await expect(command('들여쓰기')).toBeDisabled();
  await expect(command('내어쓰기')).toBeDisabled();
  await page.keyboard.press('Escape');
  await text(2).fill('결정 사항과 담당자를 한 줄씩 기록합니다.');
  await saved();
  await menu(2);
  await command('글머리 목록').click();
  await saved();
  const other = await page.context().newPage();
  await other.goto(page.url());
  await expect(other.locator('output')).toHaveText('저장됨');
  await press(1, 'Tab');
  await depth(1, 1);
  await press(2, 'Tab');
  await depth(2, 1);
  await press(2, 'Tab');
  await depth(2, 2);
  await menu(2);
  await expect(command('위로 이동')).toBeDisabled();
  await expect(command('들여쓰기')).toBeDisabled();
  await page.keyboard.press('Escape');
  await expect(other.locator('.doc-block').nth(2)).toHaveAttribute('data-depth', '2', {
    timeout: 10000,
  });
  step('모바일 들여쓰기와 내어쓰기');
  await page.setViewportSize({ width: 390, height: 844 });
  await menu(3);
  await command('들여쓰기').click();
  await saved();
  await depth(3, 1);
  await shot('mobile');
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await menu(3);
  await command('내어쓰기').click();
  await saved();
  await depth(3, 0);
  await page.setViewportSize({ width: 1280, height: 720 });
  await press(3, 'Tab');
  await shot('desktop');
  step('자식을 포함한 이동 및 재열기');
  await press(1, 'Alt+ArrowDown');
  await expect(text(1)).toHaveText('금요일까지 초안 공유');
  await depth(2, 1);
  await depth(3, 2);
  await press(2, 'Shift+Tab');
  await depth(2, 0);
  await depth(3, 1);
  await page.reload();
  await saved();
  await depth(3, 1);
  await expect(other.locator('.doc-block').nth(2)).toHaveAttribute('data-depth', '0', {
    timeout: 10000,
  });
  await other.close();
  step('부모 복제와 원본 부모만 삭제');
  await menu(2);
  await command('복제').click();
  await saved();
  await expect(rows).toHaveCount(7);
  await depth(4, 0);
  await depth(5, 1);
  await expect(text(5)).toHaveText('결정 사항과 담당자를 한 줄씩 기록합니다.');
  await menu(2);
  await command('삭제').click();
  await saved();
  await depth(2, 0);
  await expect(text(2)).toHaveText('결정 사항과 담당자를 한 줄씩 기록합니다.');
  await depth(4, 1);
}
