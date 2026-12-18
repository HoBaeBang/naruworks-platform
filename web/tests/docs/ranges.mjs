import { expect } from '@playwright/test';

export async function ranges(page, step) {
  const rows = page.locator('.ProseMirror');
  const handles = page.locator('.block-handle');
  const bar = page.getByRole('group', { name: '선택 서식' });
  const press = (name) => bar.getByRole('button', { name, exact: true }).click();
  const button = (name) => page.getByRole('button', { name, exact: true });
  const saved = () => expect(page.locator('output')).toHaveText('저장됨', { timeout: 10000 });
  const shot = async (name) => {
    if (process.env.RANGE_SHOTS)
      await page.screenshot({ path: process.env.RANGE_SHOTS + '/' + name + '.png' });
  };
  const lines = [
    '이번 주 목표는 첫 화면을 완성하는 것입니다.',
    '기획팀은 온보딩 문구를 다듬어 주세요.',
    '디자인 검토는 금요일 오후에 진행합니다.',
  ];
  step('여러 문단 서식 검증용 본문 작성');
  for (const [i, line] of lines.entries()) {
    if (i) {
      await handles.last().click();
      await page.getByRole('menuitem', { name: '아래에 추가', exact: true }).click();
    }
    await rows.nth(i).fill(line);
    await saved();
  }
  const other = await page.context().newPage();
  await other.goto(page.url());
  await expect(other.locator('output')).toHaveText('저장됨');
  async function point(index, offset) {
    return rows.nth(index).evaluate((el, pos) => {
      const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
      let n;
      while ((n = walker.nextNode())) {
        if (n.length < pos) {
          pos -= n.length;
          continue;
        }
        const r = document.createRange();
        r.setStart(n, pos);
        r.collapse(true);
        const rect = r.getBoundingClientRect();
        return [rect.x, rect.y + rect.height / 2];
      }
      throw new Error('본문에서 선택할 위치를 찾지 못했습니다.');
    }, offset);
  }
  const start = lines[0].indexOf('첫 화면'),
    end = lines[2].indexOf('는');
  async function drag(back = false, afterDown) {
    const a = await point(0, start),
      b = await point(2, end);
    await page.mouse.move(...(back ? b : a));
    await page.mouse.down();
    await afterDown?.(a, b);
    await page.mouse.move(...(back ? a : b), { steps: 14 });
    await page.mouse.up();
    await expect(bar).toContainText('3문단');
  }
  step('줄바꿈 경계에서 첫 접속자 명단이 드래그 도중 도착해도 문단 좌표 유지');
  // 순번 메시지는 그대로 전달하고 첫 명단만 포인터를 누를 때까지 보류한다.
  let release;
  let hold = true;
  await page.routeWebSocket('**/live', (socket) => {
    const server = socket.connectToServer();
    server.onMessage((data) => {
      if (hold && Array.isArray(JSON.parse(data).presence)) {
        release = () => {
          hold = false;
          socket.send(data);
        };
      } else socket.send(data);
    });
  });
  const viewport = page.viewportSize();
  await page.setViewportSize({ width: 1100, height: 840 });
  await page.reload();
  await saved();
  await expect.poll(() => Boolean(release)).toBe(true);
  const people = button('이 페이지 접속자');
  await expect(people).toHaveCount(0);
  await drag(false, async (a, b) => {
    await expect(button('본문 수정 제안')).toHaveText('제안');
    expect(await point(0, start)).toEqual(a);
    release();
    await expect(people).toHaveText('1');
    expect(await point(0, start)).toEqual(a);
    expect(await point(2, end)).toEqual(b);
  });
  await shot('presence-drag');
  await page.mouse.click(...(await point(0, start)));
  await page.setViewportSize(viewport);

  step('문단 일부부터 다음 문단 일부까지 드래그');
  await drag();
  await shot('desktop');
  await press('굵게');
  const bold = page.locator('.ProseMirror strong');
  await expect(bold).toHaveText([lines[0].slice(start), lines[1], lines[2].slice(0, end)]);
  await saved();
  await expect(other.locator('.ProseMirror strong')).toHaveCount(3, { timeout: 10000 });
  step('한 번에 실행 취소하고 다시 실행');
  await button('실행 취소').click();
  await expect(bold).toHaveCount(0);
  await saved();
  await button('다시 실행').click();
  await expect(bold).toHaveCount(3);
  await saved();
  step('역방향 드래그와 키보드로 서식 해제');
  await drag(true);
  await expect(bar.getByRole('button', { name: '굵게' })).toHaveAttribute('aria-pressed', 'true');
  await page.keyboard.press('Control+b');
  await expect(bold).toHaveCount(0);
  await saved();
  step('Shift 클릭으로 문단에 걸쳐 링크 추가');
  await page.mouse.click(...(await point(0, start)));
  await page.keyboard.down('Shift');
  await page.mouse.click(...(await point(2, end)));
  await page.keyboard.up('Shift');
  await press('링크');
  await bar.getByRole('textbox').fill('https://example.org/guide');
  await press('링크 적용');
  await expect(page.locator('.ProseMirror a')).toHaveCount(3);
  await saved();
  step('모바일 손잡이로 인접하지 않은 두 문단에만 색상 지정');
  await page.setViewportSize({ width: 390, height: 844 });
  await handles.first().click();
  await page.getByRole('menuitem', { name: '여러 블록 선택' }).click();
  await handles.last().click();
  await button('선택 문단 서식').click();
  await expect(bar).toContainText('2문단');
  await shot('mobile');
  await press('배경색');
  await press('노랑');
  await saved();
  await page.reload();
  await saved();
  // 링크 경계에서 강조 태그가 나뉘어도 전체 본문에 빠짐없이 적용되어야 한다.
  for (const i of [0, 2])
    expect((await rows.nth(i).locator('[data-highlight=amber]').allTextContents()).join('')).toBe(
      lines[i],
    );
  await expect(rows.nth(1).locator('[data-highlight]')).toHaveCount(0);
  await expect(page.locator('.ProseMirror a')).toHaveCount(3);
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await shot('result');
  await page.setViewportSize({ width: 1280, height: 720 });
  await other.close();
}
