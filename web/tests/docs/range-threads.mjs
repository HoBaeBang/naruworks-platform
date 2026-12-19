import { expect } from '@playwright/test';
import { viewControls } from './database-views.mjs';

export async function rangeThreads(owner, guest, address, step) {
  const { dialog, saved, shot } = viewControls(owner);
  const button = (page, name) => page.getByRole('button', { name, exact: true });
  const click = async (page, name) => button(page, name).click();
  const line = (page) => page.locator('.ProseMirror').first();
  const choose = async (page, start, end) => {
    await line(page).evaluate(
      (root, [a, b]) => {
        const text = root.querySelector('p').firstChild;
        window.getSelection().setBaseAndExtent(text, a, text, b);
      },
      [start, end],
    );
  };
  const phrase = '겨울 ❄️🎨';
  const text = '첫 전시 ' + phrase + ' · 두 번째 전시 ' + phrase;
  const first = text.indexOf(phrase);
  const last = text.lastIndexOf(phrase);
  await owner.setViewportSize({ width: 1360, height: 960 });
  await guest.setViewportSize({ width: 390, height: 844 });
  await Promise.all([owner.goto(address), guest.goto(address)]);
  await saved();
  await expect(guest.locator('output')).toHaveText('보기 전용');
  await line(owner).click();
  await owner.keyboard.insertText(text);
  await expect(line(guest)).toHaveText(text);
  step('같은 구절의 두 번째 위치에서 단축키로 댓글 달기');
  await choose(guest, last, text.length);
  await click(guest, '문서 도구 더보기');
  await expect(button(guest, '선택 영역에 댓글')).toBeVisible();
  await guest.keyboard.press('Control+Alt+m');
  await expect(dialog(guest).locator('blockquote')).toHaveText(phrase);
  const message = '두 번째 전시의 색감은 조금 더 따뜻하게 갈까요?';
  await dialog(guest).getByLabel('댓글 작성').fill(message);
  await button(dialog(guest), '댓글 등록').press('Enter');
  await expect(dialog(guest).locator('.thread-entry').getByText(message)).toBeVisible();
  await guest.keyboard.press('Escape');
  await click(owner, '댓글');
  await expect(dialog().getByText(message)).toBeVisible();
  await shot(owner, 'desktop');
  await click(dialog(), '원문으로 이동');
  const highlighted = (page) =>
    page.evaluate(() => {
      const range = CSS.highlights.get('docs-thread')?.values().next().value;
      return range && [range.startOffset, range.endOffset, range.toString()];
    });
  await expect.poll(() => highlighted(owner)).toEqual([last, text.length, phrase]);
  await shot(owner, 'highlight');
  step('다른 기기 본문 변경으로 선택 초안 제출 차단');
  await expect(dialog(guest)).toHaveCount(0);
  await line(guest).click();
  await choose(guest, first, first + phrase.length);
  await expect(button(guest, '선택 영역에 댓글')).toBeVisible();
  await click(guest, '선택 영역에 댓글');
  await dialog(guest).getByLabel('댓글 작성').fill('이전 위치');
  await line(owner).click();
  await owner.keyboard.press('Home');
  const prefix = '⛄️ 안내 · ';
  await owner.keyboard.insertText(prefix);
  await expect(line(guest)).toHaveText(prefix + text);
  await expect(dialog(guest).getByText('본문이 바뀌었습니다. 닫고 다시 선택하세요.')).toBeVisible();
  await expect(button(dialog(guest), '댓글 등록')).toBeDisabled();
  await guest.keyboard.press('Escape');
  step('모바일 다크 모드에서 이동한 본문을 열고 정확한 위치 강조');
  await click(guest, '회원 메뉴');
  for (const name of ['어둡게', 'EN']) {
    const saved = guest.waitForResponse('**/api/v1/account/profile');
    await click(guest, name);
    expect((await saved).ok()).toBe(true);
  }
  await expect(guest.locator('html')).toHaveAttribute('data-theme', 'dark');
  await guest.keyboard.press('Escape');
  await click(guest, 'Comments');
  await expect(button(dialog(guest), 'Go to text')).toBeVisible();
  expect(await dialog(guest).evaluate((el) => el.scrollWidth <= el.clientWidth)).toBe(true);
  await shot(guest, 'mobile');
  await click(dialog(guest), 'Go to text');
  await expect
    .poll(() => highlighted(guest))
    .toEqual([last + prefix.length, text.length + prefix.length, phrase]);
  step('원문을 지우면 다른 기기에서 같은 문구를 추정하지 않고 기록만 표시');
  await click(guest, 'Comments');
  await line(owner).click();
  await choose(owner, prefix.length + last, prefix.length + text.length);
  await owner.keyboard.press('Backspace');
  await expect(dialog(guest).getByText('Text deleted · History')).toBeVisible();
  await expect(dialog(guest).locator('blockquote')).toHaveCount(0);
  await expect(button(dialog(guest), 'Go to text')).toHaveCount(0);
  await expect(dialog(guest).locator('.thread-entry').getByText(message)).toBeVisible();
  step('붙어 있는 같은 구절 중 앞쪽을 지워도 뒤쪽 선택 위치 유지');
  await guest.keyboard.press('Escape');
  await line(owner).click();
  await owner.keyboard.press('End');
  await owner.keyboard.insertText(phrase + phrase);
  await expect(line(guest)).toHaveText(prefix + text + phrase);
  const split = prefix.length + text.length;
  await line(guest).click();
  await choose(guest, split, split + phrase.length);
  await click(guest, 'Comment on selection');
  await dialog(guest).getByLabel('Write a comment').fill('뒤쪽 문구');
  await click(dialog(guest), 'Post comment');
  await expect(dialog(guest).locator('.thread-entry').getByText('뒤쪽 문구')).toBeVisible();
  await line(owner).click();
  await choose(owner, split - phrase.length, split);
  await owner.keyboard.press('Backspace');
  await expect(line(guest)).toHaveText(prefix + text);
  await click(dialog(guest), 'Go to text');
  await expect.poll(() => highlighted(guest)).toEqual([split - phrase.length, split, phrase]);
  step('닫은 창은 늦게 도착한 저장 응답으로 다시 열리지 않음');
  await line(guest).click();
  await choose(guest, first + prefix.length, first + prefix.length + phrase.length);
  await click(guest, 'Comment on selection');
  const late = '확인했어요';
  await dialog(guest).getByLabel('Write a comment').fill(late);
  let release;
  const hold = new Promise((done) => {
    release = done;
  });
  let accepted;
  const received = new Promise((done) => {
    accepted = done;
  });
  await guest.route('**/threads', async (route) => {
    if (route.request().method() !== 'POST') return route.continue();
    const response = await route.fetch();
    expect(response.ok()).toBe(true);
    accepted();
    await hold;
    await route.fulfill({ response });
  });
  await click(dialog(guest), 'Post comment');
  await received;
  await guest.keyboard.press('Escape');
  await expect(dialog(guest)).toHaveCount(0);
  const arrival = guest.waitForResponse(
    (response) => response.url().endsWith('/threads') && response.request().method() === 'POST',
  );
  release();
  await arrival;
  await click(owner, '댓글');
  await expect(dialog().getByText(late)).toBeVisible();
  await expect(dialog(guest)).toHaveCount(0);
}
