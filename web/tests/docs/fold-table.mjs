import { expect } from '@playwright/test';

const position = panel => panel.locator('.db-scroll').evaluate(el => [el.scrollLeft, el.scrollWidth - el.clientWidth]);
const move = (panel, left = Number.MAX_SAFE_INTEGER) => panel.locator('.db-scroll').evaluate((el, x) => new Promise(done => {
  const next = Math.min(x, el.scrollWidth - el.clientWidth);
  if (el.scrollLeft === next) return done();
  el.addEventListener('scroll', () => done(), { once: true });
  el.scrollLeft = next;
}), left);

async function pinned(panel) {
  const { fixed, width, height } = await panel.locator('.db-scroll').evaluate(el => {
    const left = el.getBoundingClientRect().left;
    const titles = [...el.querySelectorAll('thead th:first-child, tbody tr td:first-child > a')];
    const boxes = titles.map(node => node.getBoundingClientRect());
    return {
      fixed: boxes.every(b => Math.abs(b.left - left) <= 2),
      width: Math.min(...boxes.map(b => b.width)),
      height: Math.min(...boxes.map(b => b.height)),
    };
  });
  expect(fixed).toBe(true);
  expect(width).toBeGreaterThanOrEqual(44);
  expect(height).toBeGreaterThanOrEqual(44);
}

export async function foldTable(page, panel, step, shot) {
  const scroller = panel.locator('.db-scroll');
  const size = async (width, height) => {
    await page.setViewportSize({ width, height });
    await scroller.scrollIntoViewIfNeeded();
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);
  };
  step('끝 열로 이동한 직후 펼쳐도 다시 접을 때 제목과 끝 열을 유지');
  await size(360, 840);
  await scroller.evaluate(el => { el.scrollLeft = el.scrollWidth; });
  const [start, end] = await position(panel);
  expect(start).toBe(end);
  expect(start).toBeGreaterThan(300);
  await size(816, 616);
  const [wide, limit] = await position(panel);
  expect(wide).toBe(limit);
  expect(limit).toBeLessThan(start);
  await pinned(panel);
  await panel.evaluate(el => el.scrollIntoView({ block: 'start' }));
  await shot('fold-wide');
  await size(360, 840);
  await expect.poll(() => position(panel)).toEqual([end, end]);
  await pinned(panel);
  await shot('fold-end');
  step('중간 열과 한 열 안쪽 위치를 유지하고 직접 이동하면 새 위치 사용');
  await move(panel, 225);
  for (const [width, height] of [[738, 819], [416, 657], [960, 616], [840, 770], [816, 616], [320, 640]]) {
    await size(width, height);
    const [, max] = await position(panel);
    await expect.poll(async () => (await position(panel))[0]).toBe(Math.min(max, 225));
    await pinned(panel);
  }
  await size(816, 616);
  await move(panel, 42);
  await size(360, 840);
  await expect.poll(() => position(panel)).toEqual([42, end]);
  await move(panel, 270);
  await panel.getByRole('button', { name: '행 요약', exact: true }).tap();
  await expect.poll(() => position(panel)).toEqual([0, 0]);
  await panel.getByRole('button', { name: '전체 표', exact: true }).tap();
  await expect.poll(() => position(panel)).toEqual([270, end]);
  step('키보드로 제목에서 모든 속성까지 이동하고 역순으로 돌아오기');
  await size(320, 640);
  const first = scroller.locator('tbody tr').first();
  const buttons = first.getByRole('button');
  await expect(buttons).toHaveCount(4);
  await first.getByRole('link').focus();
  for (const [index, i] of [0, 1, 2, 3, 2, 1, 0].entries()) {
    await page.keyboard.press(index < 4 ? 'Tab' : 'Shift+Tab');
    await expect(buttons.nth(i)).toBeFocused();
    const frame = await scroller.boundingBox();
    const title = await first.getByRole('link').boundingBox();
    const box = await buttons.nth(i).boundingBox();
    expect(box.x).toBeGreaterThanOrEqual(title.x + title.width - 1);
    expect(box.x + box.width).toBeLessThanOrEqual(frame.x + frame.width + 1);
    expect(box.height).toBeGreaterThanOrEqual(44);
    if (i === 3) await shot('fold-focus');
  }
  await page.keyboard.press('Shift+Tab');
  await expect(first.getByRole('link')).toBeFocused();
  await pinned(panel);
}

export async function foldGroups(page, panel, step) {
  const size = (width, height) => page.setViewportSize({ width, height });
  const row = index => panel.locator('tbody tr:has(td)').nth(index);
  const place = index => row(index).evaluate(el => new Promise(done => {
    const before = window.scrollY;
    window.scrollBy(0, el.getBoundingClientRect().top + 6);
    if (before === window.scrollY) return done();
    window.addEventListener('scroll', () => done(), { once: true });
  }));
  const offset = index => row(index).evaluate(el => el.getBoundingClientRect().top);
  step('저장된 그룹 표에서 읽던 행과 마지막 열을 접기 전후에 유지');
  await size(360, 340);
  await row(0).scrollIntoViewIfNeeded();
  await move(panel);
  const [end] = await position(panel);
  expect(end).toBeGreaterThan(0);
  await place(0);
  const first = await offset(0);
  expect(Math.round(first)).toBe(-6);
  await size(738, 300);
  await expect.poll(async () => Math.abs(await offset(0) - first)).toBeLessThanOrEqual(1);
  await expect.poll(() => position(panel)).toEqual([0, 0]);
  step('가로·세로 스크롤이 모두 제한된 큰 화면에서 접어도 같은 행 복원');
  await size(816, 840);
  await expect.poll(() => offset(0)).toBeGreaterThan(0);
  await size(738, 300);
  await expect.poll(async () => Math.abs(await offset(0) - first)).toBeLessThanOrEqual(1);
  step('크기 변경 알림이 한 프레임에 합쳐져도 그룹 행 위치 복원');
  const roundTrips = async (index, y, width, height, x) => {
    const anchor = await row(index).elementHandle();
    for (let i = 0; i < 5; i++) {
      // 프레임 시작에 펼치고 실제 제한된 좌표를 읽자마자 접는다.
      await page.evaluate(() => new Promise(resolve => requestAnimationFrame(resolve)));
      await size(816, 840);
      expect(await anchor.evaluate(el => el.getBoundingClientRect().top)).toBeGreaterThan(0);
      await size(width, height);
      await expect.poll(async () => Math.abs(await offset(index) - y)).toBeLessThanOrEqual(1);
      await expect.poll(() => position(panel)).toEqual([x, x]);
    }
    await anchor.dispose();
  };
  await roundTrips(0, first, 738, 300, 0);
  step('펼친 창에서 직접 읽는 행을 바꾼 뒤 접기');
  await place(1);
  const second = await offset(1);
  expect(Math.round(second)).toBe(-6);
  await size(360, 340);
  await expect.poll(async () => Math.abs(await offset(1) - second)).toBeLessThanOrEqual(1);
  await expect.poll(() => position(panel)).toEqual([end, end]);
  step('직접 옮긴 행과 끝 열도 빠르게 펼치고 접을 때 유지');
  await roundTrips(1, second, 360, 340, end);
  await pinned(panel);
  const summaries = panel.locator('.db-scroll .db-summary');
  await expect(summaries).toHaveCount(4);
  expect(await summaries.evaluateAll(nodes => nodes.every(node => {
    const box = node.getBoundingClientRect();
    const root = node.closest('.db-scroll').getBoundingClientRect();
    return box.left >= root.left - 1 && box.right <= root.right + 1;
  }))).toBe(true);
  await size(390, 830);
  await move(panel, 0);
}

export async function foldPage(page, panel, title, step, shot) {
  step('전체 페이지에서 긴 제목을 읽으며 검색과 정렬 후에도 같은 열 유지');
  const scroller = panel.locator('.db-scroll');
  const link = panel.getByRole('link', { name: title, exact: true });
  const find = panel.getByLabel('표 검색');
  const filter = panel.locator('.db-filter');
  await page.setViewportSize({ width: 320, height: 640 });
  await panel.getByRole('button', { name: '전체 표', exact: true }).tap();
  await move(panel);
  const [left, end] = await position(panel);
  expect(left).toBe(end);
  expect(end).toBeGreaterThan(0);
  await find.fill('오시는길');
  await expect(scroller.getByRole('link')).toHaveText(title);
  await filter.press('Enter');
  await panel.getByRole('button', { name: '정렬 추가' }).press('Enter');
  await panel.getByLabel('정렬 1 기준').selectOption('desc');
  await filter.press('Enter');
  await page.setViewportSize({ width: 816, height: 616 });
  await expect(panel.getByLabel('표 검색')).toHaveValue('오시는길');
  await scroller.scrollIntoViewIfNeeded();
  await page.setViewportSize({ width: 320, height: 640 });
  await expect.poll(() => position(panel)).toEqual([end, end]);
  await expect(link).toBeVisible();
  await pinned(panel);
  const text = link.locator('span');
  expect(await text.evaluate(el => el.scrollWidth <= el.clientWidth && el.scrollHeight <= el.clientHeight)).toBe(true);
  step('제목 링크로 세로 이동할 때도 마지막 열 유지');
  await link.scrollIntoViewIfNeeded();
  await expect.poll(() => position(panel)).toEqual([end, end]);
  await shot('fold-long');
  await find.fill('');
  await expect(scroller.getByRole('link')).toHaveCount(4);
  await expect.poll(() => position(panel)).toEqual([end, end]);
}
