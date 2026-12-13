import { history } from './history.mjs';
import { nesting } from './nesting.mjs';
import { selection } from './selection.mjs';
import { expect } from '@playwright/test';
export async function blocks(page, step) {
  const other = await page.context().newPage();
  other.setDefaultTimeout(10000);
  await other.goto(page.url());
  const rows = page.locator('.doc-block');
  const text = (i) => rows.nth(i).locator('.ProseMirror');
  const saved = async () => expect(page.locator('output')).toHaveText('저장됨', { timeout: 12000 });
  const menu = async (i) => rows.nth(i).locator('.block-handle').click();
  const choose = async (name) => page.getByRole('menuitem', { name, exact: true }).click();
  const screenshot = async (name) => {
    if (process.env.BLOCK_SHOTS)
      await page.screenshot({
        path: process.env.BLOCK_SHOTS + '/' + name + '.png',
        fullPage: true,
      });
  };
  step('슬래시 명령과 즉시 입력');
  await expect(other.locator('output')).toHaveText('저장됨');
  await text(0).focus();
  await page.keyboard.press('/');
  await expect(page.getByRole('menuitem', { name: '삭제' })).toBeDisabled();
  await choose('제목 2');
  await saved();
  await page.keyboard.insertText('이번 주 목표');
  await saved();
  step('입력기가 조합을 확정한 키와 다음 Enter 구분');
  // 일반 CI에서도 IBus가 같은 시각에 보낸 두 keydown을 재현한다.
  await text(0).evaluate((el) => {
    const options = { code: 'Enter', bubbles: true, cancelable: true };
    const ime = new KeyboardEvent('keydown', {
      ...options,
      key: 'Process',
      keyCode: 229,
      isComposing: true,
    });
    const replay = new KeyboardEvent('keydown', { ...options, key: 'Enter', keyCode: 13 });
    Object.defineProperty(replay, 'timeStamp', { value: ime.timeStamp });
    el.dispatchEvent(ime);
    el.dispatchEvent(replay);
    el.dispatchEvent(new KeyboardEvent('keyup', { ...options, key: 'Enter' }));
  });
  await expect(rows).toHaveCount(1);
  await page.keyboard.press('Enter');
  await page.keyboard.insertText('첫 문서를 팀과 함께 완성합니다.');
  await saved();
  await expect(rows).toHaveCount(2);
  await expect(text(0)).toHaveText('이번 주 목표');
  await expect(text(1)).toHaveText('첫 문서를 팀과 함께 완성합니다.');
  await expect(other.locator('.doc-block[data-kind=heading2]')).toHaveText(/이번 주 목표/, {
    timeout: 10000,
  });
  await expect(other.locator('.ProseMirror').nth(1)).toHaveText('첫 문서를 팀과 함께 완성합니다.', {
    timeout: 10000,
  });
  step('추가와 인용 변환');
  await menu(1);
  await choose('아래에 추가');
  await saved();
  await text(2).focus();
  await page.keyboard.press('/');
  await choose('인용');
  await saved();
  await page.keyboard.insertText('좋은 기록은 다음 회의의 출발점입니다.');
  await saved();
  await menu(2);
  await choose('복제');
  await saved();
  await expect(text(3)).toHaveText('좋은 기록은 다음 회의의 출발점입니다.');
  step('키보드와 드래그로 블록 이동');
  await text(3).fill('금요일까지 초안 공유');
  await saved();
  await menu(3);
  await choose('글머리 목록');
  await saved();
  await text(3).focus();
  await page.keyboard.press('Alt+ArrowUp');
  await saved();
  await expect(text(2)).toHaveText('금요일까지 초안 공유');
  await rows.nth(2).locator('.block-handle').dragTo(rows.nth(1));
  await saved();
  await expect(text(1)).toHaveText('금요일까지 초안 공유');
  await menu(1);
  await choose('아래로 이동');
  await saved();
  await expect(text(2)).toHaveText('금요일까지 초안 공유');
  await screenshot('blocks');
  step('명령 메뉴와 모바일 블록 삭제');
  await menu(1);
  await screenshot('menu');
  await page.keyboard.press('Escape');
  await expect(text(1)).toBeFocused();
  await page.setViewportSize({ width: 390, height: 844 });
  await screenshot('mobile');
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await menu(2);
  await choose('삭제');
  await saved();
  await expect(rows).toHaveCount(3);
  await expect(other.locator('.doc-block')).toHaveCount(3, { timeout: 10000 });
  await expect(other.locator('.ProseMirror').nth(2)).toHaveText(
    '좋은 기록은 다음 회의의 출발점입니다.',
  );
  await other.close();
  await page.setViewportSize({ width: 1280, height: 720 });
  await page.reload();
  await saved();
  await expect(rows).toHaveCount(3);
  await expect(rows.nth(0)).toHaveAttribute('data-kind', 'heading2');
  await expect(rows.nth(2)).toHaveAttribute('data-kind', 'quote');
  step('분할 응답 유실과 연속 Enter 입력');
  let delayed;
  const requests = [];
  await page.route('**/blocks', (r) => {
    requests.push(r.request().postDataJSON().changeId);
    if (requests.length === 1) delayed = r;
    else return r.continue();
  });
  await text(2).focus();
  await text(2).evaluate((node) => {
    const selection = window.getSelection();
    selection.selectAllChildren(node);
    selection.collapseToEnd();
  });
  await page.keyboard.press('Enter');
  await expect.poll(() => !!delayed).toBe(true);
  expect(delayed.request().postDataJSON().operation.offset).toBe(
    '좋은 기록은 다음 회의의 출발점입니다.'.length,
  );
  await page.keyboard.insertText('첫 번째');
  await page.keyboard.press('Enter');
  await page.keyboard.insertText('두 번째');
  step('연속 입력 직후 화면 확인');
  await expect(rows).toHaveCount(5);
  await expect(text(3)).toHaveText('첫 번째');
  await expect(text(4)).toHaveText('두 번째');
  step('분할 응답 재전송과 재열기');
  expect((await delayed.fetch()).ok()).toBe(true);
  await delayed.abort('failed');
  await saved();
  expect(requests).toHaveLength(3);
  expect(requests[0]).toBe(requests[1]);
  await page.reload();
  await saved();
  await expect(rows).toHaveCount(5);
  await expect(text(3)).toHaveText('첫 번째');
  await expect(text(4)).toHaveText('두 번째');
  await page.unroute('**/blocks');
  await selection(page, step, saved);
  await nesting(page, step, saved);
  await history(page, step, saved);
}
