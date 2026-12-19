import { expect } from '@playwright/test';
import { viewControls } from './database-views.mjs';

const button = (scope, name) => scope.getByRole('button', { name, exact: true });
const line = (page) => page.locator('.doc-body .ProseMirror').first();
const cell = (page) => page.locator('.db-panel dd').first();
const incremental = (url) => url.searchParams.has('afterSeq');

// 실제 요청과 서버 응답의 전달 시점만 통제한다.
async function intercept(page, path, act) {
  let held;
  await page.route(path, (r) => { held = r; }, { times: 1 });
  await act();
  await expect.poll(() => Boolean(held)).toBe(true);
  return held;
}

async function approve(route, seq) {
  const response = await route.fetch();
  expect(response.ok()).toBe(true);
  expect((await response.json()).seq).toBe(seq);
  return response;
}

async function lost(page, path, original, seq) {
  const retry = await intercept(page, path, () => original.abort('failed'));
  expect(retry.request().postData() === original.request().postData()).toBe(true);
  await retry.fulfill({ response: await approve(retry, seq) });
}

export async function reconnectEdits(owner, editor, address, step) {
  const { saved, dialog, shot } = viewControls(owner);
  const create = async (action, field, name, save = action) => {
    await button(owner, action).click();
    await dialog().getByLabel(field).fill(name);
    await button(dialog(), save).click();
    await expect(dialog()).toHaveCount(0);
    await saved();
  };
  const edit = async (page, value) => {
    await cell(page).getByRole('button').press('Enter');
    await dialog(page).getByLabel('장소').fill(value);
    await button(dialog(page), '저장').press('Enter');
  };
  const change = async (page, value) => {
    await edit(page, value);
    await expect(dialog(page)).toHaveCount(0);
    await expect(cell(page)).toHaveText(value);
    await saved(page);
  };
  const check = async (text, value) => {
    for (const page of [owner, editor]) {
      await expect(line(page)).toHaveText(text);
      await expect(cell(page)).toHaveText(value);
      await saved(page);
    }
  };
  step('두 기기에서 같은 행 페이지의 본문과 속성을 열기');
  await owner.setViewportSize({ width: 1380, height: 900 });
  await editor.setViewportSize({ width: 390, height: 844 });
  await owner.goto(address);
  await saved();
  await create('데이터베이스 만들기', '데이터베이스 이름', '전시 일정');
  await owner.locator('.doc-tree').getByText('전시 일정').click();
  await saved();
  await create('행 추가', '행 제목', '개막식');
  await create('속성 추가', '속성 이름', '장소', '저장');
  await owner.getByRole('table').getByRole('link', { name: '개막식' }).click();
  await saved();
  await line(owner).fill('전시 안내');
  await saved();
  await change(owner, '본관');
  const row = owner.url();
  const path = address.replace('/docs/', '/api/v1/docs/documents/') + '?pageId=' + row.split('/').at(-1);
  const snapshot = async (page) => {
    const result = await page.request.get(path);
    expect(result.ok()).toBe(true);
    return result.json();
  };
  const base = (await snapshot(owner)).headSeq;
  const heads = [];
  let connect;
  let pause = false;
  await editor.routeWebSocket('**/live', async (socket) => {
    if (pause) await new Promise((resolve) => { connect = resolve; });
    const server = socket.connectToServer();
    server.onMessage((data) => {
      const frame = JSON.parse(data);
      if (Number.isSafeInteger(frame.headSeq)) heads.push(frame.headSeq);
      socket.send(data);
    });
  });
  await editor.addInitScript(() => {
    window.WebSocket = class extends WebSocket {
      constructor(...args) {
        super(...args);
        if (this.url.endsWith('/live')) window.disconnectDocument = () => this.close();
      }
    };
  });
  await editor.goto(row);
  await check('전시 안내', '본관');
  await expect.poll(() => heads.at(-1)).toBe(base);

  step('값 승인을 보류하고 연결이 끊긴 뒤의 권한 조회 응답도 지연');
  const value = await intercept(editor, '**/blocks', () => edit(editor, '별관'));
  await approve(value, base + 1);
  await expect(cell(owner)).toHaveText('별관');
  pause = true;
  const late = await intercept(editor, incremental, () => editor.evaluate(() => window.disconnectDocument()));
  const canceled = editor.waitForEvent('requestfailed', (request) => request === late.request());
  const old = await late.fetch();
  await expect(editor.locator('output')).toHaveText('재연결 중');
  expect((await old.json()).headSeq).toBe(base + 1);

  step('다른 기기에서 승인 응답을 기다리며 추가 입력한 본문까지 자동 저장한 뒤 속성 변경');
  const first = await intercept(owner, '**/changes', () => line(owner).fill('전시 안내 🎨'));
  const approved = await approve(first, base + 2);
  await line(owner).fill('전시 안내 🎨 오전');
  await first.fulfill({ response: approved });
  await saved();
  expect((await snapshot(owner)).blocks.map((b) => b.text)).toEqual(['전시 안내 🎨 오전']);
  await change(owner, '중앙홀');
  expect((await snapshot(owner)).headSeq).toBe(base + 4);

  step('종전 권한 조회가 끝나기 전에 재연결해 누락 순번 수신');
  await expect.poll(() => Boolean(connect)).toBe(true);
  pause = false;
  connect();
  await expect.poll(() => heads.at(-1)).toBe(base + 4);
  await lost(editor, '**/blocks', value, base + 1);
  await expect(dialog(editor)).toHaveCount(0);
  await check('전시 안내 🎨 오전', '중앙홀');
  await canceled;
  await check('전시 안내 🎨 오전', '중앙홀');
  expect((await snapshot(editor)).headSeq).toBe(base + 4);

  step('두 기기에서 같은 값을 수정하면 409 후 입력 보존과 명시적 검토');
  const stale = await intercept(editor, '**/blocks', () => edit(editor, '편집자 초안'));
  await change(owner, '주 전시장');
  const rejected = await stale.fetch();
  expect(rejected.status()).toBe(409);
  expect((await rejected.json()).code).toBe('DOC_RESYNC_REQUIRED');
  await stale.fulfill({ response: rejected });
  const panel = dialog(editor);
  await expect(panel.getByLabel('장소')).toHaveValue('편집자 초안');
  await expect(panel.getByRole('alert')).toContainText('주 전시장');
  await expect(button(panel, '저장')).toBeDisabled();
  const keep = button(panel, '최신 내용 확인 후 입력 유지');
  await expect(keep).toBeEnabled();
  expect((await snapshot(editor)).headSeq).toBe(base + 5);
  await shot(editor, 'review');
  await keep.press('Enter');
  await button(panel, '저장').press('Enter');
  await expect(panel).toHaveCount(0);
  await check('전시 안내 🎨 오전', '편집자 초안');

  step('본문 앞뒤 입력과 속성 변경을 합치고 본문 승인 응답 유실 후 원래 요청으로 재시도');
  // 느린 기기에서 클릭 위치가 먼저 반영된 뒤 Home이 문단 처음으로 이동한다.
  // 다음 selectionchange에서 클릭 위치로 되돌아가면 실제 전송 범위가 달라진다.
  const cdp = await editor.context().newCDPSession(editor);
  await cdp.send('Emulation.setCPUThrottlingRate', { rate: 4 });
  await line(editor).click();
  await editor.keyboard.press('Home');
  const input = editor.locator('.doc-input-bar');
  await expect(input).toBeVisible();
  const paragraph = await intercept(editor, '**/changes', () => editor.keyboard.insertText('오늘 '));
  await expect(input).toBeVisible();
  await expect(line(editor)).toBeFocused();
  await cdp.send('Emulation.setCPUThrottlingRate', { rate: 1 });
  await cdp.detach();
  const start = paragraph.request().postDataJSON();
  expect(start).toMatchObject({ baseSeq: base + 6, range: { start: 0, end: 0 }, text: '오늘 ' });
  await expect(line(editor)).toHaveText('오늘 전시 안내 🎨 오전');
  await line(owner).click();
  await owner.keyboard.press('End');
  const sent = owner.waitForRequest('**/changes');
  await owner.keyboard.insertText(' 열 시');
  const end = '전시 안내 🎨 오전'.length;
  expect((await sent).postDataJSON()).toMatchObject({
    blockId: start.blockId, baseSeq: base + 6, range: { start: end, end }, text: ' 열 시',
  });
  await saved();
  await change(owner, '소극장');
  const before = await snapshot(owner);
  expect(before.headSeq).toBe(base + 8);
  expect(before.blocks.map(b => b.text)).toEqual(['전시 안내 🎨 오전 열 시']);
  await approve(paragraph, base + 9);
  const finalText = '오늘 전시 안내 🎨 오전 열 시';
  const merged = await snapshot(owner);
  expect(merged.headSeq).toBe(base + 9);
  expect(merged.blocks.map(b => b.text)).toEqual([finalText]);
  await lost(editor, '**/changes', paragraph, base + 9);
  await check(finalText, '소극장');
  await Promise.all([owner.reload(), editor.reload()]);
  await check(finalText, '소극장');
  for (const page of [owner, editor]) {
    const doc = await snapshot(page);
    expect(doc.headSeq).toBe(base + 9);
    expect(doc.blocks.map((b) => b.text)).toEqual([finalText]);
    if (page === editor) expect(doc.undo.seq).toBe(base + 9);
  }
  await shot(owner, 'desktop');
  await shot(editor, 'mobile');
  step('조합 중 연결이 끊기고 다른 회원으로 바뀌면 순번이 같아도 진행 중인 편집을 닫기');
  await editor.route('**/catalog/revision', (route) => route.abort());
  await line(editor).click();
  await line(editor).dispatchEvent('compositionstart');
  await expect(input.locator('button:disabled')).toHaveCount(4);
  pause = true;
  connect = undefined;
  const delayed = await intercept(editor, incremental, () => editor.evaluate(() => window.disconnectDocument()));
  expect((await delayed.fetch()).ok()).toBe(true);
  await expect.poll(() => Boolean(connect)).toBe(true);
  // 두 시험 회원은 모두 같은 문서의 편집자다. 새 연결 자체는 열 수 있다.
  await editor.context().addCookies(await owner.context().cookies());
  const count = heads.length;
  pause = false;
  connect();
  await expect.poll(() => heads.length).toBeGreaterThan(count);
  expect(heads.at(-1)).toBe(base + 9);
  await expect(editor.getByRole('alert')).toContainText('문서를 열 수 없습니다');
  await expect(line(editor)).toHaveCount(0);
  await expect(input).toHaveCount(0);
  await expect(cell(editor)).toHaveCount(0);
  await expect(line(owner)).toHaveText(finalText);
}
