import { test, expect, type Page, type Browser } from '@playwright/test';
import type {} from './probe';

async function open(page: Page, snapshot?: number[]) {
  await page.goto('/tests/docs/probe.html');
  await page.evaluate((data) => {
    window.probe = window.openProbe(data);
  }, snapshot);
  await page.getByRole('textbox').focus();
}
async function pair(page: Page, browser: Browser) {
  const other = await browser.newPage();
  await open(page);
  await open(other, await changes(page));
  return other;
}
const changes = (page: Page, vector?: number[]) =>
  page.evaluate((v) => window.probe.changes(v), vector);
const vector = (page: Page) => page.evaluate(() => window.probe.vector());
const receive = (page: Page, update: number[]) =>
  page.evaluate((bytes) => window.probe.receive(bytes), update);
const title = (page: Page) => page.evaluate(() => window.probe.title());
const tree = (page: Page) => page.evaluate(() => window.probe.tree());

async function composition(page: Page, text: string) {
  const cdp = await page.context().newCDPSession(page);
  await cdp.send('Input.imeSetComposition', {
    text,
    selectionStart: text.length,
    selectionEnd: text.length,
  });
  return async (final: string) => {
    await cdp.send('Input.insertText', { text: final });
    await cdp.detach();
  };
}

test('동일 위치의 한글 조합 중 도착한 변경을 확정 후 한 번만 합친다', async ({ page, browser }) => {
  const peer = await pair(page, browser);
  const base = await vector(page);
  const commitA = await composition(page, '나');
  const commitB = await composition(peer, '다');
  await commitA('날');
  await expect.poll(() => title(page)).toBe('날');
  const a = await changes(page, base);
  await receive(peer, a);
  expect(await peer.evaluate(() => window.probe.pending())).toBe(1);
  await commitB('달');
  await expect.poll(() => peer.evaluate(() => window.probe.pending())).toBe(0);
  const b = await changes(peer, base);
  await receive(page, b);
  await receive(page, b);
  const result = await title(page);
  expect(['날달', '달날']).toContain(result);
  await expect(page.getByRole('textbox')).toHaveText(result);
  await expect(peer.getByRole('textbox')).toHaveText(result);
  expect(await title(peer)).toBe(result);
  await peer.close();
});

test('분리된 상태에서 블록 이동과 삭제가 겹쳐도 재전송으로 되살아나지 않는다', async ({
  page,
  browser,
}) => {
  const peer = await pair(page, browser);
  const base = await vector(page);
  await page.evaluate(() => {
    window.probe.move();
  });
  await peer.evaluate(() => {
    window.probe.remove();
  });
  expect(await tree(page)).toEqual({ note: { parent: 'archive', body: '회의록' } });
  const moved = await changes(page, base);
  const deleted = await changes(peer, base);
  for (let n = 0; n < 2; n++) {
    await receive(page, deleted);
    await receive(peer, moved);
  }
  expect(await tree(page)).toEqual({});
  expect(await tree(peer)).toEqual({});
  await peer.close();
});

test('오프라인 양방향 변경, 순서 역전·중복 수신, 스냅샷 재열기', async ({ page, browser }) => {
  const peer = await pair(page, browser);
  const base = await vector(peer);
  await page.keyboard.insertText('회의');
  await expect.poll(() => title(page)).toBe('회의');
  const first = await changes(page, base);
  const middle = await vector(page);
  await page.keyboard.insertText(' 자료');
  await expect.poll(() => title(page)).toBe('회의 자료');
  const second = await changes(page, middle);
  await peer.keyboard.insertText('안건');
  await expect.poll(() => title(peer)).toBe('안건');
  await receive(page, await changes(peer, base));
  await receive(peer, second);
  await receive(peer, first);
  await receive(peer, first);
  const result = await title(page);
  expect(['회의 자료안건', '안건회의 자료']).toContain(result);
  expect(await title(peer)).toBe(result);
  await open(peer, await changes(page));
  await expect(peer.getByRole('textbox')).toHaveText(result);
  expect(await tree(peer)).toEqual(await tree(page));
  await peer.close();
});
