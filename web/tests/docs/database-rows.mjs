import { expect } from '@playwright/test';

export async function databaseRows(owner, editor, address, step) {
  const button = (scope, name) => scope.getByRole('button', { name, exact: true });
  const dialog = (scope) => scope.getByRole('dialog');
  const saved = (page) => expect(page.locator('output')).toHaveText('저장됨');
  const shot = async (page, name) => {
    if (process.env.DOCS_PAGE_SHOTS)
      await page.screenshot({ path: process.env.DOCS_PAGE_SHOTS + '/' + name + '.png' });
  };
  const modal = dialog(owner);
  const create = async (action, field, name) => {
    await button(owner, action).click();
    await modal.getByLabel(field).fill(name);
    await button(modal, action).click();
    await saved(owner);
  };
  const choose = async (row, before, mode, capture = false) => {
    await expect(button(owner, '행 권한')).toBeEnabled();
    await button(owner, '행 권한').press('Enter');
    await expect(modal.getByLabel('공유 회원').locator('option')).toHaveCount(1);
    await expect(modal.getByLabel('공유 회원')).not.toContainText('@');
    await modal.getByLabel('대상 행').selectOption({ label: row });
    const selector = modal.getByLabel('행 접근 범위');
    await expect(selector).toHaveValue(before);
    await expect(button(modal, '행 권한 저장')).toBeDisabled();
    await selector.selectOption(mode);
    if (capture) await shot(owner, 'settings');
    await button(modal, '행 권한 저장').press('Enter');
    await expect(modal).toHaveCount(0);
    await saved(owner);
  };
  await owner.setViewportSize({ width: 1440, height: 880 });
  await owner.goto(address);
  await saved(owner);
  step('원본과 세 행 준비');
  await create('데이터베이스 만들기', '데이터베이스 이름', '전시 일정');
  await owner.locator('.doc-tree').getByText('전시 일정').click();
  await saved(owner);
  for (const row of ['시사회', '개막식', '정기 공연']) await create('행 추가', '행 제목', row);
  await button(owner, '속성 추가').click();
  await modal.getByLabel('속성 이름').fill('장소');
  await button(modal, '저장').click();
  for (const [row, place] of [['시사회', '별관'], ['개막식', '본관']]) {
    await button(owner, row + ' · 장소 · 비어 있음').click();
    await modal.getByLabel('장소').fill(place);
    await button(modal, '저장').click();
    await saved(owner);
  }
  // 실제 연결에서 정상 종료 프레임을 보내 프록시와 브라우저가 함께 재연결하도록 한다.
  await editor.addInitScript(() => {
    window.WebSocket = class extends WebSocket {
      constructor(...args) {
        super(...args);
        if (this.url.endsWith('/live')) window.disconnectDocument = () => this.close();
      }
    };
  });
  const updates = [];
  editor.on('websocket', (ws) => {
    if (ws.url().endsWith('/live'))
      ws.on('framereceived', ({ payload }) => updates.push(JSON.parse(payload.toString())));
  });
  const table = editor.getByRole('table');
  await editor.goto(owner.url());
  await saved(editor);
  await expect(button(editor, '행 권한')).toHaveCount(0);
  step('저장 전인 셀을 숨기고 뒤늦은 저장 거부');
  await button(editor, '시사회 · 장소 · 별관').click();
  await dialog(editor).getByLabel('장소').fill('미승인 장소');
  await editor.route((url) => url.searchParams.has('afterSeq'), (r) => r.abort(), { times: 1 });
  let held;
  await editor.route('**/blocks', (route) => { held = route; });
  await button(dialog(editor), '저장').click();
  await expect.poll(() => Boolean(held)).toBe(true);
  await choose('1 · 시사회', 'inherit', 'hidden', true);
  const absent = async () => {
    await expect(editor.locator('body')).not.toContainText(/시사회|별관|미승인 장소/);
    await expect(editor.locator('input[value="미승인 장소"]')).toHaveCount(0);
  };
  await absent();
  await expect(table).toContainText('정기 공연');
  await expect(dialog(editor)).toHaveCount(0);
  await held.continue();
  await editor.unroute('**/blocks');
  await saved(editor);
  await absent();
  await expect(button(owner, '시사회 · 장소 · 별관')).toBeVisible();
  step('다른 행의 초안을 보존하고 읽기 전용 행은 값과 제목만 표시');
  await button(editor, '정기 공연 · 장소 · 비어 있음').click();
  await dialog(editor).getByLabel('장소').fill('중앙홀');
  await choose('2 · 개막식', 'inherit', 'readOnly');
  await expect(dialog(editor).getByLabel('장소')).toHaveValue('중앙홀');
  await button(dialog(editor), '최신 내용 확인 후 입력 유지').click();
  await button(dialog(editor), '저장').click();
  await saved(editor);
  await expect(button(owner, '정기 공연 · 장소 · 중앙홀')).toBeVisible();
  await expect(table).toContainText('읽기 전용');
  await expect(table).toContainText('본관');
  await expect(button(editor, '개막식 · 장소 · 본관')).toHaveCount(0);
  for (const action of ['페이지 관리', '구조 잠금', '페이지 복제', '속성 추가'])
    await expect(button(editor, action)).toHaveCount(0);
  await shot(editor, 'table');
  step('실시간 재연결과 읽기 전용 행의 모바일 재열기');
  await editor.evaluate(() => window.disconnectDocument());
  await expect(editor.locator('output')).toHaveText('재연결 중');
  await saved(editor);
  await absent();
  await table.getByRole('link', { name: /개막식/ }).click();
  await editor.setViewportSize({ width: 390, height: 820 });
  await expect(editor.locator('output')).toHaveText('보기 전용');
  await expect(editor.locator('.doc-page-title')).toContainText('읽기 전용');
  await button(editor, '문서 도구 더보기').click();
  await expect(button(editor, '제목 변경')).toHaveCount(0);
  await expect(editor.locator('[contenteditable=true]')).toHaveCount(0);
  await absent();
  await shot(editor, 'mobile');
  step('상속 복원 후 본문 저장 대기 중 읽기 전용으로 변경');
  await choose('2 · 개막식', 'readOnly', 'inherit');
  await saved(editor);
  const body = editor.locator('.ProseMirror').first();
  await body.fill('공연 순서');
  await saved(editor);
  // 편집자의 직전 본문 저장 순번을 소유자가 확인한 뒤 권한 설정을 시작한다.
  await owner.reload();
  await saved(owner);
  let writing;
  await editor.route('**/changes', (route) => { writing = route; }, { times: 1 });
  await body.fill('미승인 본문');
  await expect.poll(() => Boolean(writing)).toBe(true);
  await choose('2 · 개막식', 'inherit', 'readOnly');
  await expect(editor.locator('output')).toHaveText('보기 전용');
  await expect(body).toHaveText('공연 순서');
  await writing.continue();
  await expect(editor.locator('body')).not.toContainText('미승인 본문');
  step('열린 본문의 숨김과 직접 주소 재접속 차단');
  await choose('2 · 개막식', 'readOnly', 'hidden');
  const denied = async () => {
    await expect(editor.locator('output')).toHaveText('연결 종료');
    await expect(editor.locator('body')).not.toContainText(/개막식|본관|공연 순서|미승인 본문/);
  };
  await denied();
  await editor.reload();
  await denied();
  await choose('2 · 개막식', 'hidden', 'inherit');
  await editor.reload();
  await saved(editor);
  await expect(body).toHaveText('공연 순서');
  step('같은 제목을 원본 순서로 구분하고 선택한 행만 제한');
  await create('행 추가', '행 제목', '정기 공연');
  await editor.goto(owner.url());
  await saved(editor);
  await expect(table.getByRole('link', {name:'정기 공연'})).toHaveCount(2);
  await choose('4 · 정기 공연', 'inherit', 'hidden');
  await expect(table.getByRole('link', {name:'정기 공연'})).toHaveCount(1);
  await expect(button(editor, '정기 공연 · 장소 · 중앙홀')).toBeVisible();
  await expect(editor.locator('body')).not.toHaveClass(/doc-checking-row/);
  expect(updates.some((event) => event.rowSeq > 0)).toBe(true);
  for (const event of updates) {
    if ('cursors' in event) {
      expect(Object.keys(event).sort()).toEqual(['baseSeq', 'cursors']);
      expect(Number.isSafeInteger(event.baseSeq)).toBe(true);
      for (const cursor of event.cursors) {
        expect(Object.keys(cursor).sort()).toEqual(['backward', 'name', 'spans']);
        expect(cursor.name === null || typeof cursor.name === 'string').toBe(true);
        expect(typeof cursor.backward).toBe('boolean');
        for (const span of cursor.spans) {
          expect(Object.keys(span).sort()).toEqual(['blockId', 'blockSeq', 'end', 'start']);
          expect(typeof span.blockId).toBe('string');
          expect([span.blockSeq, span.start, span.end].every(Number.isSafeInteger)).toBe(true);
        }
      }
      continue;
    }
    if ('presence' in event) {
      expect(Object.keys(event)).toEqual(['presence']);
      for (const person of event.presence) {
        expect(Object.keys(person).sort()).toEqual(['connections', 'mine', 'name']);
        expect(typeof person.mine).toBe('boolean');
        expect(person.name === null || typeof person.name === 'string').toBe(true);
        expect(Number.isSafeInteger(person.connections) && person.connections > 0).toBe(true);
      }
      continue;
    }
    for (const [name, value] of Object.entries(event)) {
      expect(['headSeq', 'rowSeq', 'columnSeq']).toContain(name);
      expect(Number.isSafeInteger(value)).toBe(true);
    }
  }
}
