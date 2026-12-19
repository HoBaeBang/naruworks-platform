import { expect } from '@playwright/test';
import { viewControls } from './database-views.mjs';

export async function liveCursors(owner, guest, mobile, address, step) {
  const { saved, shot, dialog } = viewControls(owner);
  const line = (tab, n = 0) => tab.locator('.ProseMirror').nth(n);
  const caret = (tab) => tab.locator('.doc-peer-caret');
  const button = (tab, name) => tab.getByRole('button', { name, exact: true });
  const highlight = (tab) => tab.evaluate(() =>
    Array.from(CSS.highlights.get('docs-peer-0') ?? []).map((r) => r.toString()),
  );
  const select = (page, n, a, b) => line(page, n).evaluate((el, [from, to]) => {
    const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
    const nodes = [];
    while (walker.nextNode()) nodes.push(walker.currentNode);
    const at = (pos) => {
      for (const node of nodes) {
        if (pos <= node.length) return [node, pos];
        pos -= node.length;
      }
      throw new Error('선택 위치가 문단을 벗어났습니다.');
    };
    window.getSelection().setBaseAndExtent(...at(from), ...at(to));
  }, [a, b]);
  for (const page of [owner, guest, mobile]) {
    await page.addInitScript(() => {
      window.cursorPackets = [];
      window.WebSocket = class extends WebSocket {
        constructor(...args) {
          super(...args);
          if (this.url.endsWith('/live')) window.disconnectDocument = () => this.close();
        }
        send(data) {
          if (this.url.endsWith('/live')) {
            const value = JSON.parse(data);
            if (value.type === 'cursor') {
              window.cursorPackets.push({
                keys: Object.keys(value).sort(),
                spans: value.spans.map((s) => Object.keys(s).sort()),
                size: data.length,
              });
            }
          }
          super.send(data);
        }
      };
    });
    await page.setViewportSize(page === mobile ? { width: 390, height: 844 } : { width: 1360, height: 900 });
  }
  await Promise.all([owner, guest, mobile].map((page) => page.goto(address)));
  await saved();
  await expect(button(owner, '이 페이지 접속자')).toHaveText('2');
  step('모바일 회원 메뉴에서 키보드로 다크 테마와 영어 선택');
  await button(mobile, '문서 도구 더보기').press('Enter');
  await expect(button(mobile, '이 페이지 접속자')).toHaveText('2');
  await button(mobile, '문서 도구 더보기').press('Escape');
  await button(mobile, '회원 메뉴').press('Enter');
  for (const name of ['어둡게', 'EN']) {
    await expect(button(mobile, name)).toBeEnabled();
    const response = mobile.waitForResponse('**/api/v1/account/profile');
    await button(mobile, name).press('Enter');
    expect((await response).ok()).toBe(true);
  }
  await mobile.keyboard.press('Escape');

  step('한글과 이모지, 서식을 가로지르는 선택과 키보드 커서');
  const text = '전시장 🎨 입구에서 만나요.';
  const second = '작품 해설은 오후 두 시에 시작합니다.';
  await line(owner).fill(text);
  await saved();
  await line(owner, 1).fill(second);
  await saved();
  await line(owner).click();
  await select(owner, 0, 4, 6);
  await owner.keyboard.press('Control+b');
  await saved();
  await expect(line(guest).locator('strong')).toHaveText('🎨');
  await expect(line(mobile).locator('strong')).toHaveText('🎨');
  await select(owner, 0, 9, 0);
  await expect(caret(guest)).toHaveText('지민');
  await expect(caret(mobile)).toHaveText('지민');
  await expect.poll(() => highlight(guest)).toEqual([text.slice(0, 9)]);
  await expect.poll(() => highlight(mobile)).toEqual([text.slice(0, 9)]);
  await expect(caret(owner)).toHaveCount(0);
  await shot(guest, 'desktop');
  await shot(mobile, 'mobile');
  const x = () => caret(guest).evaluate((el) => el.getBoundingClientRect().x);
  const initialX = await x();
  await owner.keyboard.press('ArrowRight');
  await expect.poll(() => highlight(guest)).toEqual([]);
  await expect(caret(guest)).toHaveText('지민');
  expect(await x()).toBeGreaterThan(initialX);

  step('두 문단을 양방향으로 드래그하면 실제 포인터를 놓은 위치에 이름이 표시됨');
  const point = (tab, n, offset) => line(tab, n).evaluate((el, pos) => {
    const r = document.createRange();
    r.setStart(el.querySelector('p').firstChild, pos);
    r.collapse(true);
    const rect = r.getBoundingClientRect();
    return [rect.x, rect.y + rect.height / 2];
  }, offset);
  for (const reverse of [false, true]) {
    step('커서 실제 드래그 ' + (reverse ? '역방향' : '정방향'));
    const first = await point(owner, 0, 2);
    const last = await point(owner, 1, 5);
    await owner.mouse.move(...(reverse ? last : first));
    await owner.mouse.down();
    await owner.mouse.move(...(reverse ? first : last), { steps: 12 });
    await owner.mouse.up();
    await expect(owner.getByRole('group', { name: '선택 서식' })).toContainText('2문단');
    await expect.poll(() => highlight(guest)).toEqual([text.slice(2), second.slice(0, 5)]);
    const [left, center] = await point(guest, reverse ? 0 : 1, reverse ? 2 : 5);
    await expect.poll(() => caret(guest).evaluate((el, [x, y]) => {
      const rect = el.getBoundingClientRect();
      return Math.abs(rect.left - x) < 2 && y >= rect.top && y <= rect.bottom;
    }, [left, center])).toBe(true);
  }
  await shot(guest, 'backward');
  await owner.keyboard.press('Escape');
  await line(owner).click();
  await expect.poll(() => highlight(guest)).toEqual([]);
  await expect(caret(guest)).toHaveText('지민');

  step('모달이나 숨긴 탭에 이전 커서가 남지 않음');
  await button(owner, '이 페이지 접속자').press('Enter');
  await expect(dialog()).toBeVisible();
  await expect(caret(guest)).toHaveCount(0);
  await owner.keyboard.press('Escape');
  await line(owner).click();
  await expect(caret(guest)).toHaveText('지민');
  const hide = (value) => owner.evaluate((hidden) => {
    if (hidden) Object.defineProperty(document, 'hidden', { value: true, configurable: true });
    else delete document.hidden;
    document.dispatchEvent(new Event('visibilitychange'));
  }, value);
  await hide(true);
  await expect(caret(guest)).toHaveCount(0);
  await hide(false);
  await expect(caret(guest)).toHaveText('지민');

  step('스크롤 후 본문과 같은 거리만큼 표시를 이동하고 레이아웃에 영향 없음');
  await owner.keyboard.press('End');
  const read = () => guest.evaluate(() => {
    const line = document.querySelector('.ProseMirror');
    const node = line.querySelector('p').lastChild;
    const range = document.createRange();
    range.setStart(node, node.length);
    range.collapse(true);
    const anchor = range.getBoundingClientRect();
    const caret = document.querySelector('.doc-peer-caret')?.getBoundingClientRect();
    return { caret: caret?.top, x: caret?.left, anchor: anchor.top, end: anchor.left, line: line.getBoundingClientRect().top };
  });
  // 이전 폭에서 그린 커서도 좁아진 문단 안에 들어갈 수 있어 끝 글자의 두 좌표로 확인한다.
  async function aligned() {
    await expect.poll(async () => {
      const pos = await read();
      return pos.x === pos.end && pos.caret === pos.anchor;
    }).toBe(true);
    return read();
  }
  const wide = await aligned();
  await guest.setViewportSize({ width: 1100, height: 590 });
  const compact = await aligned();
  expect(compact.x).not.toBe(wide.x);
  // 접힌 도구 모음 아래의 짧은 문서도 실제로 스크롤되게 높이만 더 줄인다.
  await guest.setViewportSize({ width: 1100, height: 430 });
  step('도구를 접은 낮은 창에서 좌표와 스크롤 이동 거리 확인');
  const before = await aligned();
  expect(before.x).toBe(compact.x);
  const distance = await guest.evaluate(() => {
    const initial = scrollY;
    window.scrollBy(0, 50);
    return scrollY - initial;
  });
  expect(distance).toBeGreaterThan(0);
  await expect.poll(read).toEqual({
    ...before,
    caret: before.caret - distance,
    anchor: before.anchor - distance,
    line: before.line - distance,
  });

  step('보기 회원이 브라우저로 두 문단을 역방향 선택하고 문서를 떠나면 지워짐');
  await guest.evaluate(() => {
    const [first, last] = document.querySelectorAll('.ProseMirror p');
    window.getSelection().setBaseAndExtent(last.firstChild, 5, first.firstChild, 2);
  });
  await expect.poll(() => highlight(owner)).toEqual([text.slice(2), second.slice(0, 5)]);
  await expect(caret(owner)).toHaveText('서윤');
  await guest.locator('.doc-tools a').click();
  await expect(guest).toHaveURL(/\/drive$/);
  await expect(caret(guest)).toHaveCount(0);
  await expect(caret(owner)).toHaveCount(0);
  await guest.goto(address);
  await expect(caret(guest)).toHaveText('지민');
  await expect(caret(owner)).toHaveCount(0);

  step('여러 탭의 위치는 따로 표시하고 본인 위치를 중복 표시하지 않음');
  await select(guest, 1, 0, 5);
  await select(mobile, 0, 0, 3);
  await expect(caret(owner)).toHaveText(['서윤', '서윤']);
  await expect(caret(guest)).toHaveCount(1);
  await expect(caret(mobile)).toHaveCount(1);
  await guest.close();
  await expect(caret(owner)).toHaveCount(1);
  await mobile.evaluate(() => window.getSelection().removeAllRanges());
  await expect(caret(owner)).toHaveCount(0);

  step('미승인 입력을 보류하면 기존 위치가 지워지고 승인 뒤 복원됨');
  let held;
  await owner.route('**/changes', (route) => { held = route; }, { times: 1 });
  await line(owner, 1).click();
  await owner.keyboard.press('End');
  await owner.keyboard.insertText(' 반가워요.');
  await expect.poll(() => Boolean(held)).toBe(true);
  await expect(caret(mobile)).toHaveCount(0);
  await expect(line(mobile, 1)).toHaveText(second);
  await held.continue();
  await saved();
  await expect(line(mobile, 1)).toHaveText(second + ' 반가워요.');
  await owner.keyboard.press('Home');
  await expect(caret(mobile)).toHaveText('지민');

  step('한글 조합 중에는 위치를 지우고 확정된 뒤에만 표시');
  await owner.keyboard.press('End');
  const cdp = await owner.context().newCDPSession(owner);
  await cdp.send('Input.imeSetComposition', { text: '한', selectionStart: 1, selectionEnd: 1 });
  await expect(caret(mobile)).toHaveCount(0);
  await expect(line(mobile, 1)).toHaveText(second + ' 반가워요.');
  await cdp.send('Input.insertText', { text: ' 한글' });
  await cdp.detach();
  await saved();
  await expect(line(mobile, 1)).toHaveText(second + ' 반가워요. 한글');
  await expect(caret(mobile)).toHaveText('지민');

  step('재연결 시 명단과 위치를 비운 뒤 현재 본문에서 재개');
  await mobile.evaluate(() => window.disconnectDocument());
  await expect(caret(mobile)).toHaveCount(0);
  await expect(caret(mobile)).toHaveText('지민');
  const packets = await owner.evaluate(() => window.cursorPackets);
  expect(packets.some((p) => p.spans.length)).toBe(true);
  for (const packet of packets) {
    expect(packet.size).toBeLessThanOrEqual(1024);
    expect(packet.keys).toEqual(['backward', 'baseSeq', 'spans', 'type']);
    for (const keys of packet.spans) expect(keys).toEqual(['blockId', 'blockSeq', 'end', 'start']);
  }
  step('공유 회수 후 이전 위치와 원문이 남지 않음');
  await button(owner, '회원 공유').click();
  for (const name of ['변경', '공유 취소', '공유 취소']) await button(dialog(), name).click();
  await expect(mobile.locator('output')).toHaveText('Disconnected');
  await expect(caret(mobile)).toHaveCount(0);
  await expect(mobile.locator('body')).not.toContainText(text);
  await expect.poll(() => highlight(mobile)).toEqual([]);
}
