import { expect } from '@playwright/test';

export async function toc(page, address, step, reader) {
  const saved = () => expect(page.locator('output')).toHaveText('저장됨', { timeout: 10000 });
  const button = (name) => page.getByRole('button', { name, exact: true });
  const menu = (index) => page.locator('.block-handle').nth(index).click();
  const item = (name) => page.getByRole('menuitem', { name, exact: true });
  const command = async (index, name) => {
    await menu(index);
    await item(name).click();
    await saved();
  };
  const text = (index) => page.locator('.ProseMirror').nth(index);
  const add = async (index, kind, value) => {
    if (index > 1) await command(index - 1, '아래에 추가');
    await command(index, kind);
    await text(index).fill(value);
    await saved();
  };
  const shot = async (name) => {
    if (process.env.TOC_SHOTS)
      await page.screenshot({ path: process.env.TOC_SHOTS + '/' + name + '.png', fullPage: true });
  };
  const nav = page.locator('.doc-toc');
  const items = nav.locator('button');
  step('목차 검색, 빈 상태와 메뉴 변환');
  await page.setViewportSize({ width: 1280, height: 840 });
  await page.goto(address);
  await saved();
  await page.getByRole('textbox', { name: '문서 제목' }).fill('신규 입사자 안내서');
  await button('제목 저장').click();
  await expect(button('제목 저장')).toHaveCount(0);
  await text(0).focus();
  await page.keyboard.press('/');
  for (const query of ['목차', 'table of contents', 'toc']) {
    await page.getByRole('searchbox', { name: '블록 검색' }).fill(query);
    await expect(item('목차')).toHaveAttribute('data-active', 'true');
  }
  await page.keyboard.press('Enter');
  await saved();
  await expect(nav).toBeFocused();
  await expect(nav).toContainText('제목 1~4');
  await button('실행 취소').click();
  await saved();
  await expect(nav).toHaveCount(0);
  await command(0, '목차');
  await add(1, '제목 1', '첫 주에 할 일');
  await add(2, '제목 2', '업무 환경 설정');
  await add(3, '토글', '팀별 준비 사항');
  await add(4, '제목 3', '디자인 팀');
  await add(5, '제목 4', '자료 모음');
  await command(5, '복제');
  await expect(nav.locator('span')).toHaveText(['H1', 'H2', 'H3', 'H4', 'H4']);
  await menu(2);
  await expect(item('목차')).toBeDisabled();
  await page.keyboard.press('Escape');
  step('접힌 토글의 같은 이름 제목을 키보드로 구분해 이동');
  const toggle = page.locator('.doc-toggle');
  await toggle.click();
  await expect(text(6)).toBeHidden();
  await nav.focus();
  await page.keyboard.press('Tab');
  await expect(items.first()).toBeFocused();
  await items.last().press('Enter');
  await expect(text(6)).toBeFocused();
  await expect(toggle).toHaveAttribute('aria-expanded', 'true');
  step('보기 전용 탭의 탐색과 제목 수정·이동·삭제 반영');
  const guest = await reader();
  const other = guest.locator('.doc-toc button');
  await guest.locator('.doc-toggle').click();
  await other.nth(3).press('Space');
  await expect(guest.locator('.ProseMirror').nth(5)).toBeFocused();
  await expect(guest.locator('.block-handle')).toHaveCount(0);
  await other.last().focus();
  const changed = '디자인 시스템과 공용 컴포넌트 사용 안내';
  await text(6).fill(changed);
  await expect(items.last()).toContainText(changed);
  await saved();
  await expect(other.last()).toContainText(changed);
  await expect(other.last()).toBeFocused();
  await command(6, '위로 이동');
  await expect(other.nth(3)).toContainText(changed);
  await expect(other.nth(3)).toBeFocused();
  await command(6, '삭제');
  await expect(other).toHaveCount(4);
  await guest.close();
  await shot('desktop');
  step('모바일 재열기와 영어 어두운 테마');
  await page.setViewportSize({ width: 390, height: 844 });
  await page.reload();
  await saved();
  await expect(items.last()).toContainText(changed);
  await button('회원 메뉴').click();
  await button('어둡게').click();
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
  await button('EN').click();
  await expect(page.locator('output')).toHaveText('Saved');
  await page.reload();
  await expect(nav).toHaveAccessibleName('Table of contents');
  await expect(items.last()).toHaveAccessibleName('Heading 4, ' + changed);
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await shot('mobile');

  step('다른 탭에서 목차로 변환한 빈 문단에 대기 중인 원문 보존');
  await nav.focus();
  await page.keyboard.press('Enter');
  await expect(page.locator('output')).toHaveText('Saved');
  // 같은 브라우저의 세션 잠금이 요청을 직렬화하므로 다른 기기를 별도 컨텍스트로 재현한다.
  const context = await page.context().browser().newContext({
    storageState: await page.context().storageState(),
  });
  const writer = await context.newPage();
  await writer.goto(address);
  await expect(writer.locator('output')).toHaveText('Saved');
  let pending;
  await writer.route('**/changes', (route) => {
    pending = route;
  });
  const draft = writer.locator('.ProseMirror').nth(1);
  await draft.fill('입력 중인 내용');
  await expect.poll(() => Boolean(pending)).toBe(true);
  await menu(1);
  await item('Table of contents').click();
  await expect(nav).toHaveCount(2);
  await pending.continue();
  await expect(writer.locator('output')).toHaveText('Save paused');
  await expect(draft).toBeVisible();
  await expect(draft).toHaveText('입력 중인 내용');
  await context.close();
}
