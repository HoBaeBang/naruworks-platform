import { expect } from '@playwright/test';
import { randomUUID } from 'node:crypto';
import { readFileSync } from 'node:fs';

export async function presentation(owner, url, { doc, file, member }, step, reader, disconnect) {
  const address = url + '/docs/' + doc;
  const api = url + '/api/v1';
  const path = api + '/docs/documents/' + doc;
  const button = (name) => owner.getByRole('button', { name, exact: true });
  const saved = () => expect(owner.locator('output')).toHaveText('저장됨', { timeout: 10000 });
  const read = async () => (await owner.request.get(path)).json();
  const start = button('발표 시작');
  const stage = owner.locator('.doc-stage');
  const count = stage.locator('.stage-tools span');
  const shot = async (name) => {
    if (process.env.PRESENTATION_SHOTS)
      await owner.screenshot({ path: process.env.PRESENTATION_SHOTS + '/' + name + '.png' });
  };
  step('미저장 제목과 본문 보호, 구분선 없는 문서');
  await owner.setViewportSize({ width: 1280, height: 800 });
  await owner.goto(address);
  await saved();
  const title = owner.getByRole('textbox', { name: '문서 제목' });
  await title.fill('첫 주 온보딩 안내');
  await expect(start).toBeDisabled();
  await button('제목 저장').click();
  await expect(start).toBeEnabled();
  let pending;
  await owner.route(
    '**/changes',
    (route) => {
      pending = route;
    },
    { times: 1 },
  );
  const opening = '우리 팀에 오신 것을 환영합니다';
  await owner.locator('.ProseMirror').last().fill(opening);
  await expect.poll(() => Boolean(pending)).toBe(true);
  await expect(start).toBeDisabled();
  await pending.continue();
  await saved();
  await start.click();
  await expect(count).toHaveText('1 / 1');
  await expect(stage).toContainText(opening);
  await expect(button('다음 슬라이드')).toBeDisabled();
  await owner.keyboard.press('Escape');
  await expect(start).toBeFocused();

  step('처음·연속·중첩·마지막 구분선과 여러 종류의 블록 준비');
  const session = await owner.request.get(api + '/auth/session');
  const headers = { 'x-csrf-token': session.headers()['x-csrf-token'] };
  const snapshot = await read();
  let baseSeq = snapshot.headSeq;
  let id = snapshot.blocks[1].blockId;
  async function change(data, blockId = id) {
    const response = await owner.request.post(path + (data.operation ? '/blocks' : '/changes'), {
      headers,
      data: { blockId, baseSeq, changeId: randomUUID(), ...data },
    });
    expect(response.status()).toBe(200);
    const reply = await response.json();
    baseSeq = reply.seq;
    return reply.createdBlockId;
  }
  const op = (operation, blockId) => change({ operation }, blockId);
  const convert = (kind, blockId) => op({ action: 'convert', kind }, blockId);
  async function add(kind, text) {
    id = await op({ action: 'add' });
    if (typeof kind === 'object') await op(kind);
    else if (kind !== 'paragraph') await convert(kind);
    if (text) await change({ text });
  }
  await convert('divider', snapshot.blocks[0].blockId);
  await convert('heading1');
  await add('paragraph', '오늘은 팀원들과 인사를 나누고, 첫 주에 필요한 도구를 함께 설정합니다.');
  await add('callout', '오전 10시 · 한강 회의실에서 만나요.');
  await add('divider');
  await add('divider');
  await add('heading2', '첫 주 일정');
  await add({
    action: 'setTable',
    cells: [
      ['요일', '함께 할 일'],
      ['월요일', '팀 소개와 장비 수령'],
      ['화요일', '업무 환경 설정'],
    ],
  });
  await add({
    action: 'setSource',
    kind: 'code',
    language: 'typescript',
    text: 'const team = "NaruWorks";',
  });
  await add('checklist', '공유 문서 확인');
  await add('toggle', '개발 환경 준비');
  await add('bullet', '편집기 설치');
  await add('divider');
  await add('heading2', '참고 자료');
  await add('paragraph', '팀별 주요 일정을 확인해 주세요.\n'.repeat(50) + '마지막 안내');
  await add('divider');
  await owner.reload();
  await saved();
  const attach = async (name, mimeType, buffer) => {
    await owner.locator('.doc-block[data-kind=checklist] .block-handle').click();
    const picker = owner.waitForEvent('filechooser');
    await owner.getByRole('menuitem', { name: '파일 첨부' }).click();
    await (await picker).setFiles({ name, mimeType, buffer });
    await expect(owner.locator('.doc-body')).toContainText(name);
    await saved();
  };
  await attach('장비 안내.txt', 'text/plain', Buffer.from('준비물'));
  await attach(
    '주간 일정.png',
    'image/png',
    readFileSync('../docs/assets/design-j/calendar-example.png'),
  );
  const approved = await read();
  await owner.evaluate(() => window.scrollTo(0, 90));
  const scroll = await owner.evaluate(() => window.scrollY);
  await start.focus();
  await owner.keyboard.press('Enter');
  await expect(stage).toBeVisible();
  await expect(count).toHaveText('1 / 3');
  await expect(stage.getByRole('heading', { level: 1 })).toHaveText(opening);
  await expect(stage.locator('hr,.block-handle,[contenteditable=true]')).toHaveCount(0);
  await expect(button('이전 슬라이드')).toBeDisabled();
  expect(await stage.locator('.doc-body').evaluate((el) => el.clientWidth)).toBeGreaterThan(900);
  await shot('desktop');
  step('발표 중 키보드 읽기 전용, 토글·표·원문·이미지·파일 표시');
  for (const key of [
    'Control+z',
    'Control+y',
    'Control+b',
    'Control+f',
    'Backspace',
    '/',
    'Enter',
    'ArrowRight',
  ])
    await owner.keyboard.press(key);
  await expect(count).toHaveText('2 / 3');
  await expect(stage.getByRole('table')).toContainText('장비 수령');
  await expect(stage.locator('.doc-source')).toContainText('NaruWorks');
  await expect(stage.locator('.doc-attachment')).toContainText('장비 안내.txt');
  await expect(stage.getByRole('checkbox')).toBeDisabled();
  await expect(
    stage.locator('.block-handle,[contenteditable=true],.table-caption,.source-bar button'),
  ).toHaveCount(0);
  await expect(stage.getByRole('button', { name: '이미지 설명 편집' })).toHaveCount(0);
  await stage.locator('.doc-image img').scrollIntoViewIfNeeded();
  await expect
    .poll(() => stage.locator('.doc-image img').evaluate((el) => el.naturalWidth))
    .toBeGreaterThan(0);
  await stage.locator('.doc-toggle').click();
  await expect(stage.getByText('편집기 설치')).toBeHidden();
  await button('다음 슬라이드').click();
  await expect(count).toHaveText('3 / 3');
  await expect(stage.locator('[data-depth="1"]')).not.toHaveCount(0);
  const paper = stage.locator('.stage-page');
  await paper.evaluate((el) => (el.scrollTop = el.scrollHeight));
  expect(await paper.evaluate((el) => el.scrollTop)).toBeGreaterThan(0);
  await owner.keyboard.press('ArrowLeft');
  await expect(count).toHaveText('2 / 3');
  expect(await paper.evaluate((el) => el.scrollTop)).toBe(0);
  await owner.keyboard.press('Escape');
  await expect(start).toBeFocused();
  expect(await owner.evaluate(() => window.scrollY)).toBe(scroll);
  expect((await read()).headSeq).toBe(approved.headSeq);
  await expect(owner.getByText('편집기 설치')).toBeVisible();

  step('보기 전용 발표 중 다른 탭의 본문 변경·슬라이드 합치기와 권한 회수');
  const guest = await reader();
  const screen = guest.locator('.doc-stage');
  await guest.getByRole('button', { name: '발표 시작' }).click();
  await guest.keyboard.press('ArrowRight');
  await expect(screen).toContainText('첫 주 일정');
  const second = owner.locator('[data-kind=heading2] .ProseMirror').first();
  await second.fill('첫 주 세부 일정');
  await saved();
  await expect(screen).toContainText('첫 주 세부 일정', { timeout: 10000 });
  await owner.locator('[data-kind=paragraph] .block-handle').first().click();
  await owner.getByRole('menuitem', { name: '아래에 추가' }).click();
  await saved();
  await owner.locator('[data-kind=paragraph] .block-handle').nth(1).click();
  await owner.getByRole('menuitem', { name: '구분선' }).click();
  await saved();
  await expect(screen.locator('.stage-tools span')).toHaveText('3 / 4', { timeout: 10000 });
  await expect(screen).toContainText('첫 주 세부 일정');
  await owner.locator('[data-kind=divider] .block-handle').nth(4).click();
  await owner.getByRole('menuitem', { name: '삭제', exact: true }).click();
  await saved();
  await expect(screen.locator('.stage-tools span')).toHaveText('3 / 3', { timeout: 10000 });
  await expect(screen).toContainText('마지막 안내');
  const revoke = await owner.request.delete(api + '/drive/files/' + file + '/shares/' + member, {
    headers,
  });
  expect(revoke.status()).toBe(204);
  await expect(screen).toHaveCount(0, { timeout: 10000 });
  await expect(guest.locator('.doc-block')).toHaveCount(0);
  await guest.close();
  await owner.locator('[data-kind=divider] .block-handle').nth(1).click();
  await owner.getByRole('menuitem', { name: '삭제', exact: true }).click();
  await saved();

  step('모바일 영문 어두운 테마, 터치 전환과 세션 종료');
  await owner.setViewportSize({ width: 390, height: 844 });
  await button('회원 메뉴').click();
  await button('어둡게').click();
  await button('EN').click();
  await expect(owner.locator('output')).toHaveText('Saved');
  await owner.reload();
  await expect(owner.locator('html')).toHaveAttribute('data-theme', 'dark');
  await button('More document tools').tap();
  await button('Start presentation').tap();
  await expect(count).toHaveText('1 / 2');
  await shot('mobile');
  const cdp = await owner.context().newCDPSession(owner);
  for (const [type, x] of [
    ['touchStart', 320],
    ['touchMove', 105],
    ['touchEnd', 0],
  ])
    await cdp.send('Input.dispatchTouchEvent', { type, touchPoints: x ? [{ x, y: 190 }] : [] });
  await cdp.detach();
  await expect(count).toHaveText('2 / 2');
  expect(await paper.evaluate((el) => el.scrollWidth <= el.clientWidth)).toBe(true);
  await button('Previous slide').tap();
  await expect(count).toHaveText('1 / 2');
  await button('Exit presentation').tap();
  await expect(stage).toHaveCount(0);
  await button('Start presentation').tap();
  await expect(stage).toBeVisible();
  step('서비스 숨김으로 소켓이 끊기고 재조회가 404인 경우 발표 화면 제거');
  // 실제 서버의 숨김과 소켓 종료는 docs_sync에서 검증하고, 여기서는 동일한 응답을 재현한다.
  await owner.route(
    path + '?afterSeq=*',
    (route) => route.fulfill({ status: 404, json: { code: 'NOT_FOUND' } }),
    { times: 1 },
  );
  disconnect();
  await expect(stage).toHaveCount(0, { timeout: 10000 });
  await expect(owner.locator('.doc-block')).toHaveCount(0);
  step('로그아웃 시 발표 화면 제거');
  await owner.reload();
  await button('More document tools').tap();
  await button('Start presentation').tap();
  await expect(stage).toBeVisible();
  const logout = await owner.request.post(api + '/auth/logout', { headers });
  expect(logout.ok()).toBe(true);
  await expect(stage).toHaveCount(0, { timeout: 10000 });
  await expect(owner.locator('.doc-block')).toHaveCount(0);
}
