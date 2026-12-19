import { expect } from '@playwright/test';

export async function content(page, step) {
  const rows = page.locator('.doc-block');
  const text = (i) => rows.nth(i).locator('.ProseMirror');
  const focusEnd = async (i) => {
    await text(i).focus();
    await text(i).evaluate(async (node) => {
      const end = node.querySelector('p').lastChild;
      const sel = window.getSelection();
      if (sel.isCollapsed && sel.focusNode === end && sel.focusOffset === end.length) return;
      const changed = new Promise((resolve) =>
        document.addEventListener('selectionchange', resolve, { once: true }),
      );
      sel.collapse(end, end.length);
      await changed;
    });
  };
  const menu = async (i) => rows.nth(i).locator('.block-handle').click();
  const command = (name) => page.getByRole('menuitem', { name, exact: true });
  const saved = async () => expect(page.locator('output')).toHaveText('저장됨', { timeout: 10000 });
  const choose = async (name) => {
    await command(name).click();
    await saved();
  };
  const fill = async (i, value) => {
    await text(i).fill(value);
    await saved();
  };
  const append = async (i, kind, value) => {
    await menu(i - 1);
    await choose('아래에 추가');
    await text(i).focus();
    await page.keyboard.press('/');
    await choose(kind);
    if (value) await fill(i, value);
  };
  const shot = async (name) => {
    if (process.env.CONTENT_SHOTS)
      await page.screenshot({
        path: process.env.CONTENT_SHOTS + '/' + name + '.png',
        fullPage: true,
      });
  };
  step('할 일 목록과 단축키');
  await menu(0);
  await choose('제목 2');
  await fill(0, '이번 주 할 일');
  await append(1, '체크리스트', '모바일 화면 검토');
  await text(1).focus();
  await page.keyboard.press('Control+Enter');
  await saved();
  await expect(rows.nth(1).getByRole('checkbox')).toBeChecked();
  await append(2, '체크리스트', '팀별 피드백 정리');
  step('구분선 입력 보호와 콜아웃');
  await menu(2);
  await expect(command('구분선')).toBeDisabled();
  await page.keyboard.press('Escape');
  await append(3, '구분선');
  await expect(page.getByRole('separator', { name: '구분선' })).toBeFocused();
  await page.keyboard.press('Enter');
  await saved();
  await menu(4);
  await expect(command('들여쓰기')).toBeDisabled();
  await choose('콜아웃');
  await fill(4, '금요일 오후 3시까지 최종 의견을 남겨 주세요.');
  step('토글의 하위 번호 목록과 연속 입력');
  await append(5, '토글', '배포 당일 순서');
  await append(6, '번호 목록', '공지사항 게시');
  await expect(rows.nth(6)).toHaveAttribute('data-depth', '1');
  await focusEnd(6);
  await page.keyboard.press('Enter');
  await page.keyboard.insertText('서비스 상태 확인');
  await saved();
  await expect(rows.nth(7)).toHaveAttribute('data-number', '2');
  await expect(text(6)).toHaveText('공지사항 게시');
  await expect(text(7)).toHaveText('서비스 상태 확인');
  await page.reload();
  await saved();
  await expect(rows.nth(1).getByRole('checkbox')).toBeChecked();
  await shot('desktop');
  const other = await page.context().newPage();
  await other.goto(page.url());
  await expect(other.locator('output')).toHaveText('저장됨');
  step('접힌 자식의 원격 편집과 체크 상태 동기화');
  const toggle = page.locator('.doc-toggle');
  await toggle.click();
  await expect(rows.nth(6)).toBeHidden();
  await expect(other.locator('.doc-block').nth(6)).toBeVisible();
  await other.locator('.ProseMirror').nth(6).fill('배포 공지 게시');
  await expect(other.locator('output')).toHaveText('저장됨');
  await expect(text(6)).toHaveText('배포 공지 게시', { timeout: 10000 });
  await expect(rows.nth(6)).toBeHidden();
  await page.setViewportSize({ width: 390, height: 844 });
  await rows.nth(2).getByRole('checkbox').click();
  await saved();
  await expect(other.getByRole('checkbox').nth(1)).toBeChecked({ timeout: 10000 });
  await expect(toggle).toHaveAttribute('aria-expanded', 'false');
  await page.getByRole('button', { name: '문서 도구 더보기' }).click();
  await page.locator('.doc-tools').getByRole('button', { name: '실행 취소', exact: true }).click();
  await saved();
  await expect(rows.nth(2).getByRole('checkbox')).not.toBeChecked();
  await expect(rows.nth(7)).toBeHidden();
  await shot('collapsed');
  await toggle.click();
  await expect(text(6)).toBeVisible();
  await expect(text(6)).toHaveText('배포 공지 게시');
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await shot('mobile');
  step('토글 단축키와 접힌 하위 문단 건너뛰기');
  await text(5).focus();
  await page.keyboard.press('Control+Enter');
  await expect(rows.nth(6)).toBeHidden();
  await page.keyboard.press('Control+Enter');
  await expect(rows.nth(6)).toBeVisible();
  await menu(7);
  await choose('내어쓰기');
  await expect(rows.nth(7)).toHaveAttribute('data-number', '1');
  await toggle.click();
  await expect(rows.nth(6)).toBeHidden();
  await expect(rows.nth(7)).toBeVisible();
  await focusEnd(5);
  await page.keyboard.press('ArrowDown');
  await expect(text(7)).toBeFocused();
  await page.keyboard.press('ArrowUp');
  await expect(text(5)).toBeFocused();
  await other.close();
  await page.setViewportSize({ width: 1280, height: 720 });
}
