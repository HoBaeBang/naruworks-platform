import { readFileSync } from 'node:fs';
import { chromium, expect } from '@playwright/test';
import { createServer } from 'vite';

const input = JSON.parse(readFileSync(0, 'utf8'));
const vite = await createServer({
  configFile: false,
  logLevel: 'silent',
  envFile: false,
  server: {
    host: '127.0.0.1',
    port: 0,
    hmr: false,
    proxy: {
      '/api': { target: input.origin, ws: true, changeOrigin: false },
    },
  },
});
const sockets = [];
vite.httpServer.on('upgrade', (req, socket) => {
  if (req.url?.endsWith('/live')) sockets.push(socket);
});
await vite.listen();
const url = 'http://127.0.0.1:' + vite.httpServer.address().port;
const browser = await chromium.launch();
let stage = '초기화';
async function open(cookie) {
  const context = await browser.newContext({ locale: 'ko-KR' });
  const [name, value] = cookie.split('=');
  await context.addCookies([{ name, value, url, httpOnly: true, sameSite: 'Lax' }]);
  const page = await context.newPage();
  await page.goto(url + '/tests/docs/live.html#' + input.doc);
  await expect(page.locator('output')).toHaveText('저장됨', { timeout: 12000 });
  return page;
}
const block = (page, index = 0) => page.getByRole('textbox').nth(index);

async function compose(page, text) {
  await block(page).focus();
  const cdp = await page.context().newCDPSession(page);
  await cdp.send('Input.imeSetComposition', {
    text,
    selectionStart: text.length,
    selectionEnd: text.length,
  });
  return async (final) => {
    await cdp.send('Input.insertText', { text: final });
    await cdp.detach();
  };
}
try {
  stage = '소유자와 편집자 세션';
  const owner = await open(input.owner);
  const guest = await open(input.guest);
  await expect.poll(() => sockets.length).toBe(2);
  stage = '같은 위치 한글 조합';
  const a = await compose(owner, '나');
  const b = await compose(guest, '바');
  await a('나루');
  await expect(owner.locator('output')).toHaveText('저장됨');
  // 상대방이 입력하는 도중 첫 승인이 실제 WebSocket을 통해 도착한 뒤 확정한다.
  await expect.poll(() => guest.evaluate(() => document.documentElement.dataset.remote)).toBe('1');
  await expect(block(guest)).toHaveText('바');
  await b('바다');
  for (const page of [owner, guest])
    await expect(block(page)).toHaveText('나루바다', { timeout: 10000 });
  stage = '실시간 연결 복구';
  sockets[1].destroy();
  await block(owner, 1).click();
  await owner.keyboard.insertText('다음 회의는 월요일입니다.');
  await expect.poll(() => sockets.length).toBeGreaterThan(2);
  await expect(block(guest, 1)).toHaveText('다음 회의는 월요일입니다.', { timeout: 10000 });
  stage = '서버가 승인한 요청의 응답 유실과 재전송';
  const attempts = [];
  await guest.route('**/changes', async (route) => {
    const change = route.request().postDataJSON();
    attempts.push(change.changeId);
    if (attempts.length === 1) {
      const res = await route.fetch();
      if (!res.ok()) throw Error('최초 저장 실패');
      await route.abort('failed');
    } else await route.continue();
  });
  await block(guest, 1).click();
  await guest.keyboard.press('End');
  await guest.keyboard.insertText(' 오전 10시');
  await expect.poll(() => attempts.length, { timeout: 10000 }).toBe(2);
  expect(new Set(attempts).size).toBe(1);
  await expect(guest.locator('output')).toHaveText('저장됨');
  await expect(block(owner, 1)).toHaveText('다음 회의는 월요일입니다. 오전 10시', {
    timeout: 10000,
  });
  if (process.env.DOCS_TEST_SCREENSHOT)
    await owner.screenshot({ path: process.env.DOCS_TEST_SCREENSHOT });
  stage = '재열기와 공유 회수';
  await guest.reload();
  await expect(block(guest)).toHaveText('나루바다');
  await expect(block(guest, 1)).toHaveText('다음 회의는 월요일입니다. 오전 10시');
  await expect(guest.locator('output')).toHaveText('저장됨');
  stage = '겹치는 교체 요청에서 미승인 원문 보존';
  await guest.unroute('**/changes');
  let delayed;
  await guest.route('**/changes', (route) => {
    delayed = route;
  });
  await block(guest).fill('보류한 문장');
  await expect.poll(() => Boolean(delayed)).toBe(true);
  await block(owner).fill('먼저 저장한 문장');
  await expect
    .poll(() => owner.evaluate(() => document.documentElement.dataset.remote), { timeout: 10000 })
    .toBe('5');
  await delayed.continue();
  await expect(guest.locator('output')).toHaveText('저장 보류');
  await expect(block(guest)).toHaveText('보류한 문장');
  stage = '보류 중 편집 권한 회수';
  const session = await owner.request.get(url + '/api/v1/auth/session');
  const res = await owner.request.delete(
    url + '/api/v1/drive/files/' + input.file + '/shares/' + input.member,
    {
      headers: { 'x-csrf-token': session.headers()['x-csrf-token'] },
    },
  );
  expect(res.status()).toBe(204);
  await expect(guest.locator('output')).toHaveText('연결 종료', { timeout: 10000 });
  await expect(block(guest)).toHaveCount(0);
  await expect(block(owner)).toHaveText('먼저 저장한 문장');
} catch (error) {
  console.error('실패한 단계', stage, error.name);
  process.exitCode = 1;
} finally {
  await browser.close();
  await vite.close();
}
