import { chromium, expect } from '@playwright/test';
import { execFile } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { promisify } from 'node:util';
import { lookup } from 'node:dns/promises';

const { doc, owner, port, linux, shots } = JSON.parse(readFileSync(0, 'utf8'));
const host = linux ? '127.0.0.1' : (await lookup('host.docker.internal', { family: 4 })).address;
const url = 'http://localhost:' + port;
const x = async (...args) => (await promisify(execFile)('xdotool', args)).stdout.trim();
const keys = (...codes) => x('key', '--delay', '100', ...codes);
const browser = await chromium.launch({
  headless: false,
  executablePath: '/usr/bin/chromium',
  args: [
    '--gtk-version=3',
    '--ozone-platform=x11',
    '--disable-gpu',
    '--host-resolver-rules=MAP localhost ' + host,
  ],
});
try {
  const context = await browser.newContext({ locale: 'ko-KR' });
  const [name, value] = owner.split('=');
  await context.addCookies([{ name, value, url, httpOnly: true, sameSite: 'Lax' }]);
  const page = await context.newPage();
  page.setDefaultTimeout(10000);
  const rows = page.locator('.ProseMirror');
  const first = rows.first();
  const saved = () => expect(page.locator('output')).toHaveText('저장됨');
  const state = (row) =>
    row.evaluate((el) => {
      const selection = getSelection();
      if (!selection?.isCollapsed || !el.contains(selection.anchorNode)) return null;
      const range = document.createRange();
      range.selectNodeContents(el);
      range.setEnd(selection.anchorNode, selection.anchorOffset);
      return [el.textContent, range.toString().length];
    });
  const check = (text, offset, row = first) =>
    expect.poll(() => state(row)).toEqual([text, offset]);
  await page.goto(url + '/docs/' + doc);
  await saved();
  await expect(rows).toHaveCount(2);
  const writes = [];
  page.on('request', (req) => {
    if (req.method() === 'POST' && req.url().includes('/documents/' + doc + '/'))
      writes.push(new URL(req.url()).pathname.split('/').pop());
  });
  await first.click();
  const id = await x('search', '--onlyvisible', '--class', 'chromium');
  await x('windowfocus', '--sync', id);
  await first.evaluate((el) => {
    window.updates = [];
    el.addEventListener('compositionupdate', (e) => {
      if (e.isTrusted) window.updates.push(e.data);
    });
  });
  await keys('Shift+space', 'g', 'k', 's');
  await check('한', 1);
  expect(await page.evaluate(() => window.updates)).toEqual(['ㅎ', '하', '한']);
  // 실제 입력기에서 조합 중인 글과 커서, 입력 대상이 창 크기를 따라 유지되는지 확인한다.
  const desktop = page.viewportSize();
  const bar = page.locator('.doc-input-bar');
  for (const [width, height] of [[360, 840], [816, 616], [416, 657]]) {
    await page.setViewportSize({ width, height });
    await expect(bar).toBeVisible();
    await expect(bar.locator('button:disabled')).toHaveCount(4);
    await expect(first).toBeFocused();
    await check('한', 1);
    expect(writes).toEqual([]);
  }
  await page.setViewportSize(desktop);
  await expect(bar).toHaveCount(0);
  await expect(first).toBeFocused();
  await check('한', 1);
  await keys('BackSpace');
  await check('하', 1);
  await keys('s', 'r', 'm', 'f');
  await check('한글', 2);
  // 자동 저장 대기 시간(110ms)이 지나도 조합 중인 문단은 전송하지 않는다.
  await page.waitForTimeout(400);
  expect(writes).toEqual([]);
  const snapshot = await page.evaluate(
    async (id) => (await fetch('/api/v1/docs/documents/' + id)).json(),
    doc,
  );
  expect(snapshot.blocks[0].text).toBe('');
  await keys('Left');
  await check('한글', 1);
  await saved();
  await check('한글', 1);
  await keys('space', 'w', 'n', 'f', 'd', 'm', 'l', 'space');
  await check('한 줄의 글', 5);
  await keys('Right');
  await saved();
  await check('한 줄의 글', 6);

  const second = rows.nth(1);
  await second.focus();
  await keys('End');
  await check('🌊', 2, second);
  await keys('Left');
  await check('🌊', 0, second);
  await keys('s', 'k', 'f', 'n');
  await check('나루🌊', 2, second);
  const shot = (name) =>
    shots &&
    page.locator('.doc-paper').screenshot({ path: '/shots/' + name + '.png', caret: 'initial' });
  await shot('composition');
  await keys('Return');
  await saved();
  await expect(rows).toHaveText(['한 줄의 글', '나루🌊']);
  await check('나루🌊', 2, second);
  expect(writes).toContain('changes');
  expect(writes).not.toContain('blocks');
  await shot('commit');
  await keys('Return');
  await expect(rows).toHaveCount(3);
  await saved();
  await check('🌊', 0, rows.nth(2));
  expect(writes.filter((path) => path === 'blocks')).toHaveLength(1);
  await shot('split');
  await page.reload();
  await saved();
  await expect(rows).toHaveText(['한 줄의 글', '나루', '🌊']);
} finally {
  await browser.close();
}
