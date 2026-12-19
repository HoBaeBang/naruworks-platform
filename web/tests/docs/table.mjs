import { expect } from '@playwright/test';

export async function tables(page, step) {
  const text = page.locator('.ProseMirror').first();
  const dialog = page.getByRole('dialog', { name: '일반 표' });
  const table = page.getByRole('table', { name: '일반 표' });
  const cell = (r, c) => dialog.getByRole('textbox', { name: `${r}행 ${c}열`, exact: true });
  const command = (name) => dialog.getByRole('button', { name, exact: true });
  const saved = () => expect(page.locator('output')).toHaveText('저장됨', { timeout: 10000 });
  const shot = async (name) => {
    if (process.env.TABLE_SHOTS)
      await page.screenshot({
        path: process.env.TABLE_SHOTS + '/' + name + '.png',
        fullPage: true,
      });
  };
  const save = async () => {
    await command('표 저장').click();
    await expect(dialog).toHaveCount(0);
    await saved();
  };
  step('일반 표 생성과 행·열 추가');
  await text.focus();
  await page.keyboard.press('/');
  await page.getByRole('menuitem', { name: '일반 표', exact: true }).click();
  await expect(cell(1, 1)).toBeFocused();
  await cell(3, 3).focus();
  await command('행 추가').click();
  await expect(cell(4, 3)).toBeFocused();
  await command('열 추가').click();
  await expect(cell(4, 4)).toBeFocused();
  const data = [
    ['작업 항목', '담당', '마감일', '진행 상황'],
    ['첫 화면 검토', '디자인팀', '1월 12일', '완료'],
    ['모바일 테스트', '개발팀', '1월 14일', '진행 중'],
    ['안내문 게시', '운영팀', '1월 15일', '예정'],
  ];
  for (const [r, row] of data.entries())
    for (const [c, value] of row.entries()) await cell(r + 1, c + 1).fill(value);
  await cell(2, 2).focus();
  await page.keyboard.press('Enter');
  await expect(cell(3, 2)).toBeFocused();
  await shot('editor');
  await save();
  await expect(table.getByRole('columnheader')).toHaveCount(4);
  await expect(table.getByRole('row')).toHaveCount(4);
  await expect(table.getByText('모바일 테스트')).toBeVisible();
  await text.evaluate((el) => el.blur());
  await page.mouse.move(1, 1);
  await shot('desktop');
  const other = await page.context().newPage();
  await other.goto(page.url());
  const remote = other.locator('.doc-table');
  await expect(remote).toContainText('모바일 테스트');
  step('모바일 표 편집과 행·열 삭제 확인');
  await page.setViewportSize({ width: 390, height: 844 });
  await expect(table).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await table.getByText('모바일 테스트').click();
  await expect(cell(3, 1)).toBeFocused();
  await cell(3, 1).fill('모바일 검토');
  await shot('mobile');
  await cell(4, 4).focus();
  page.once('dialog', (d) => d.dismiss());
  await command('행 삭제').click();
  await expect(cell(4, 4)).toHaveValue('예정');
  page.once('dialog', (d) => d.accept());
  await command('행 삭제').click();
  page.once('dialog', (d) => d.accept());
  await command('열 삭제').click();
  await expect(cell(3, 3)).toHaveValue('1월 14일');
  await expect(cell(4, 4)).toHaveCount(0);
  await save();
  await expect(remote).toContainText('모바일 검토', { timeout: 10000 });
  await expect(remote.getByRole('row')).toHaveCount(3);
  await expect(remote.getByRole('columnheader')).toHaveCount(3);
  step('다른 탭의 표 변경을 덮어쓰지 않고 초안 유지');
  await table.getByText('모바일 검토').click();
  await cell(3, 1).fill('내 초안');
  await remote.getByText('모바일 검토').click();
  await other.getByRole('textbox', { name: '3행 1열' }).fill('다른 탭에서 수정');
  await other.getByRole('button', { name: '표 저장' }).click();
  await expect(page.locator('.doc-table')).toContainText('다른 탭에서 수정', { timeout: 10000 });
  await command('표 저장').click();
  await expect(dialog.getByRole('alert')).toContainText('저장할 수 없습니다');
  await expect(cell(3, 1)).toHaveValue('내 초안');
  page.once('dialog', (d) => d.accept());
  await command('취소').click();
  await other.close();
  step('표를 실행 취소하고 재열기');
  await page.getByRole('button', { name: '문서 도구 더보기' }).click();
  await page.getByRole('button', { name: '실행 취소', exact: true }).click();
  await saved();
  await expect(table).toContainText('모바일 검토');
  await page.reload();
  await saved();
  await expect(table).toContainText('모바일 검토');
  await page.locator('.block-handle').first().click();
  await expect(page.getByRole('menuitem', { name: '본문', exact: true })).toBeDisabled();
  await page.keyboard.press('Escape');
  await page.setViewportSize({ width: 1280, height: 720 });
}
