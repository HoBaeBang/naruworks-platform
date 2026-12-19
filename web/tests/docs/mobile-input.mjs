import { expect } from '@playwright/test';

export async function mobileInput(page, step, shot) {
  const size = (width, height) => page.setViewportSize({ width, height });
  const bar = page.getByRole('group', { name: '모바일 본문 편집' });
  const button = name => bar.getByRole('button', { name, exact: true });
  const lines = page.locator('.doc-body .ProseMirror');
  const first = lines.first();
  const saved = () => expect(page.locator('output')).toHaveText('저장됨');
  step('제목과 편집 중인 본문 구분, 키보드 접근과 초점 복귀');
  await size(360, 657);
  await page.getByLabel('문서 제목').focus();
  await expect(bar).toBeHidden();
  await first.tap();
  await expect(bar).toBeVisible();
  await expect(page.locator('.doc-mobile-nav')).toBeHidden();
  await expect(bar.getByRole('button')).toHaveText(['블록 추가', '서식', '체크리스트', '실행 취소']);
  for (const target of await bar.getByRole('button').all()) {
    const box = await target.boundingBox();
    expect(box.width).toBeGreaterThanOrEqual(44);
    expect(box.height).toBeGreaterThanOrEqual(44);
  }
  await page.keyboard.press('Alt+F10');
  await expect(button('블록 추가')).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(first).toBeFocused();

  step('한글 조합 중 네 명령 잠금, 접기·펼치기 후 확정과 저장');
  const cdp = await page.context().newCDPSession(page);
  await cdp.send('Input.imeSetComposition', { text: '한', selectionStart: 1, selectionEnd: 1 });
  await expect(bar.locator('button:disabled')).toHaveCount(4);
  await size(816, 616);
  await expect(first).toHaveText('한');
  await expect(first).toBeFocused();
  await size(960, 616);
  await expect(bar).toBeHidden();
  await size(416, 657);
  await expect(bar.locator('button:disabled')).toHaveCount(4);
  await expect(first).toBeFocused();
  await cdp.send('Input.insertText', { text: '한강 산책 준비' });
  await cdp.detach();
  await saved();
  await expect(first).toHaveText('한강 산책 준비');

  step('기존 블록 메뉴로 제목을 정하고 새 문단과 체크리스트 만들기');
  await button('서식').tap();
  await expect(bar).toBeHidden();
  await page.getByRole('menuitem', { name: '제목 2', exact: true }).tap();
  await expect(page.locator('.doc-block[data-kind=heading2]')).toHaveCount(1);
  await saved();
  await button('블록 추가').tap();
  await expect(lines.nth(1)).toBeFocused();
  await saved();
  step('글 저장 응답을 기다리는 동안 체크리스트 명령은 한 번만 예약');
  let held;
  await page.route('**/changes', route => { held = route; }, { times: 1 });
  const operations = [];
  const track = request => {
    if (request.url().endsWith('/blocks')) operations.push(request.postDataJSON().operation.action);
  };
  page.on('request', track);
  await page.keyboard.insertText('돗자리와 물을 챙겨요.');
  await expect.poll(() => Boolean(held)).toBe(true);
  await button('체크리스트').tap();
  await expect(page.locator('output')).toHaveText('저장 중');
  await expect(bar.locator('button:disabled')).toHaveCount(4);
  expect(operations).toEqual([]);
  await held.continue();
  await expect(page.getByRole('checkbox')).toHaveCount(1);
  await saved();
  page.off('request', track);
  expect(operations).toEqual(['convert']);
  await expect(button('체크리스트')).toHaveAttribute('aria-pressed', 'true');
  await shot('input-phone');
  await button('실행 취소').tap();
  await expect(page.getByRole('checkbox')).toHaveCount(0);
  await saved();
  await expect(lines.nth(1)).toHaveText('돗자리와 물을 챙겨요.');
  await button('체크리스트').tap();
  await expect(page.getByRole('checkbox')).toHaveCount(1);
  await saved();
  await page.reload();
  await saved();
  await expect(first).toHaveText('한강 산책 준비');
  await expect(lines.nth(1)).toHaveText('돗자리와 물을 챙겨요.');
  await expect(page.getByRole('checkbox')).toHaveCount(1);

  step('긴 문단에서 키보드 위 도구와 커서 아래 한 줄 확보');
  await lines.nth(1).tap();
  await button('블록 추가').tap();
  const last = lines.nth(2);
  await expect(last).toBeFocused();
  const text = [
    '토요일 오후 세 시에 산책로 입구에서 만나요. 지하철역에서 걸어오려면 두 번째 출구를 이용하세요.',
    '처음 오는 분은 파란 안내판을 찾으면 됩니다. 길을 따라 조금 걷다 보면 왼쪽에 작은 책방이 보여요.',
    '모두 도착하면 강변을 따라 천천히 걸어갈 예정입니다. 걷다가 마음에 드는 곳이 있으면 잠시 멈춰서 풍경을 담아 보세요.',
    '돌다리를 건너면 잔디밭이 나옵니다. 나무 그늘 아래에 자리를 펴고 간식을 나눠 먹어요. 물과 가벼운 겉옷도 잊지 마세요.',
    '돌아오는 길에는 저마다 고른 사진 한 장과 그날의 소감을 나눕니다. 해가 지기 전에 출발합니다.',
  ].join(' ');
  await page.keyboard.insertText(text);
  await saved();
  const visible = () => last.evaluate(el => {
    const viewport = window.visualViewport;
    const box = document.querySelector('.doc-input-bar').getBoundingClientRect();
    const caret = window.getSelection().getRangeAt(0).getBoundingClientRect();
    return caret.height > 0 && caret.top >= viewport.offsetTop &&
      box.top - caret.bottom >= parseFloat(getComputedStyle(el).lineHeight) - 1 &&
      Math.abs(box.bottom - viewport.offsetTop - viewport.height) < 1;
  });
  await expect.poll(visible).toBe(true);
  // 모바일 키보드가 레이아웃 폭과 높이를 그대로 두고 보이는 영역만 줄이는 경우.
  await page.evaluate(() => {
    Object.defineProperties(visualViewport, {
      height: { value: 310, configurable: true },
      offsetTop: { value: 32, configurable: true },
    });
    visualViewport.dispatchEvent(new Event('resize'));
  });
  await expect.poll(visible).toBe(true);
  await expect(last).toBeFocused();
  step('직접 스크롤한 위치를 유지하고 다음 방향키 입력 때 커서로 복귀');
  await page.evaluate(async () => {
    window.scrollTo(0, 0);
    visualViewport.dispatchEvent(new Event('scroll'));
    await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
  });
  expect(await page.evaluate(() => scrollY)).toBe(0);
  await page.keyboard.press('ArrowLeft');
  await expect.poll(visible).toBe(true);
  await page.keyboard.press('ArrowRight');
  await expect.poll(visible).toBe(true);
  await page.evaluate(() => {
    delete visualViewport.height;
    delete visualViewport.offsetTop;
    visualViewport.dispatchEvent(new Event('resize'));
  });
  for (const [width, height] of [[320, 480], [738, 410], [360, 440], [816, 616]]) {
    await size(width, height);
    await expect.poll(visible).toBe(true);
    await expect(last).toBeFocused();
    await expect(last).toHaveText(text);
    if (width === 360) await shot('input-short');
    if (width === 738) await shot('input-fold');
  }
  step('긴 문단에도 서식 메뉴가 화면 안에 열리고 닫으면 커서 복귀');
  await size(360, 440);
  await expect.poll(visible).toBe(true);
  await button('서식').tap();
  await expect(page.getByRole('menuitem', { name: '제목 2', exact: true })).toBeInViewport();
  await page.keyboard.press('Escape');
  await expect(last).toBeFocused();
  await expect.poll(visible).toBe(true);
  step('줄바꿈된 문단에서 줄과 문단 시작 이동, Shift+Home의 역방향 선택 구분');
  // macOS에서는 줄과 문단의 처음으로 이동할 때 각각 ⌘←, ⌘↑를 사용한다.
  const mac = process.platform === 'darwin';
  const offsets = () => last.evaluate(el => {
    const s = window.getSelection();
    const offset = (node, index) => {
      if (!el.contains(node)) return -1;
      const range = document.createRange();
      range.selectNodeContents(el);
      range.setEnd(node, index);
      return range.toString().length;
    };
    return [offset(s.anchorNode, s.anchorOffset), offset(s.focusNode, s.focusOffset)];
  });
  await expect.poll(offsets).toEqual([text.length, text.length]);
  await page.keyboard.press(mac ? 'Meta+ArrowLeft' : 'Home');
  const [start, end] = await offsets();
  expect(start).toBeGreaterThan(0);
  expect(start).toBeLessThan(text.length);
  expect(end).toBe(start);
  await page.keyboard.press(mac ? 'Meta+ArrowRight' : 'End');
  await page.keyboard.press('Shift+Home');
  await expect.poll(offsets).toEqual([text.length, mac ? 0 : start]);
  await page.keyboard.press('ArrowRight');
  await page.keyboard.press(mac ? 'Meta+ArrowUp' : 'Control+Home');
  await expect.poll(offsets).toEqual([0, 0]);
  await expect.poll(visible).toBe(true);
  step('Shift로 문단 처음까지 선택할 때 역방향 범위 보존');
  await page.keyboard.press(mac ? 'Meta+ArrowDown' : 'Control+End');
  await expect.poll(offsets).toEqual([text.length, text.length]);
  await page.keyboard.press(mac ? 'Meta+Shift+ArrowUp' : 'Control+Shift+Home');
  await expect.poll(offsets).toEqual([text.length, 0]);
  await page.keyboard.press('ArrowRight');
  await expect.poll(offsets).toEqual([text.length, text.length]);
  step('도구에서 복귀하자마자 문단 처음으로 이동해도 이전 커서 위치로 돌아가지 않음');
  await expect.poll(visible).toBe(true);
  await shot('caret-end');
  await page.keyboard.press('Alt+F10');
  await expect(button('블록 추가')).toBeFocused();
  await page.keyboard.press('Escape');
  await page.keyboard.press(mac ? 'Meta+ArrowUp' : 'Control+Home');
  await expect(last).toBeFocused();
  // 키를 뗀 직후의 일시적인 위치뿐 아니라 선택 변경이 반영된 다음 프레임도 확인한다.
  await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  expect(await offsets()).toEqual([0, 0]);
  await expect.poll(visible).toBe(true);
  await shot('caret-start');
  await expect(last).toHaveText(text);
  await last.blur();
  await expect(bar).toBeHidden();
  await expect(page.locator('.doc-mobile-nav')).toBeVisible();
  await page.reload();
  await expect(last).toHaveText(text);
}
