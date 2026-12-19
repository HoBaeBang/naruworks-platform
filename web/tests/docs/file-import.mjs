import { tableImport } from './table-import.mjs';
import { expect } from '@playwright/test';

export async function fileImport(page, url, step) {
  const button = (name) => page.getByRole('button', { name, exact: true });
  const menu = (name) => page.getByRole('menuitem', { name, exact: true });
  const saved = () => expect(page.locator('output')).toHaveText('저장됨', { timeout: 10000 });
  const handle = page.locator('.block-handle').last();
  const dialog = page.getByRole('dialog', { name: '파일 가져오기' });
  const preview = dialog.getByRole('region', { name: '미리보기' });
  const confirm = dialog.getByRole('button', { name: '가져오기', exact: true });
  const alert = dialog.getByRole('alert');
  const open = async () => {
    await handle.click();
    await menu('파일 가져오기').click();
    await expect(dialog).toBeVisible();
  };
  const choose = (name, data) => dialog.locator('input[type=file]').setInputFiles({
    name, mimeType: 'text/plain', buffer: Buffer.from(data),
  });
  const add = async () => {
    const count = await page.locator('.block-handle').count();
    await handle.click();
    await menu('아래에 추가').click();
    await expect(page.locator('.block-handle')).toHaveCount(count + 1);
    await saved();
  };
  const shot = async (name) => {
    if (process.env.IMPORT_SHOTS)
      await page.screenshot({ path: process.env.IMPORT_SHOTS + '/' + name + '.png' });
  };

  step('파일 가져오기 · 형식 오류와 취소 시 쓰기 없음');
  await page.setViewportSize({ width: 1280, height: 810 });
  await page.goto(url + '/docs');
  await page.getByRole('textbox', { name: '문서 제목' }).fill('겨울 전시 준비');
  await button('문서 만들기').click();
  await saved();
  const path = url + '/api/v1/docs/documents/' + page.url().split('/').pop();
  const snapshot = async () => (await page.request.get(path)).json();
  const start = (await snapshot()).headSeq;
  let writes = 0;
  page.on('request', (r) => {
    if (r.method() === 'POST' && r.url().startsWith(path + '/')) writes++;
  });
  const title = page.getByRole('textbox', { name: '문서 제목' });
  await title.fill('저장되지 않은 제목');
  await open();
  await expect(dialog.getByRole('button', { name: '파일 선택' })).toBeDisabled();
  await expect(confirm).toBeDisabled();
  await page.keyboard.press('Escape');
  await expect(title).toHaveValue('저장되지 않은 제목');
  await title.fill('겨울 전시 준비');
  await open();
  await expect(confirm).toBeDisabled();
  await choose('이전.txt', '가져오지 않을 내용');
  await expect(confirm).toBeEnabled();
  await choose('공간.csv', '항목,수량\n"나눔\n자료",2');
  await expect(alert).toContainText('2행 1열');
  await expect(confirm).toBeDisabled();
  await expect(preview).toHaveCount(0);
  await choose('형식.zip', '가');
  await expect(alert).toContainText('지원');
  await choose('한도.txt', '한'.repeat(21846));
  await expect(alert).toContainText('65,536');
  await choose('정리.txt', '확인 전 취소');
  await expect(preview).toHaveText('확인 전 취소');
  await page.keyboard.press('Escape');
  await expect(dialog).toHaveCount(0);
  await expect(page.locator('.ProseMirror')).toBeFocused();

  step('파일 가져오기 · 권한 확인 도중 취소');
  await open();
  await choose('정리.txt', '늦게 도착한 권한 확인');
  let pending;
  await page.route(path, (route) => { pending = route; }, { times: 1 });
  await confirm.click();
  await expect.poll(() => Boolean(pending)).toBe(true);
  await dialog.getByRole('button', { name: '취소' }).click();
  await pending.continue();
  await expect(dialog).toHaveCount(0);
  expect((await snapshot()).headSeq).toBe(start);
  expect(writes).toBe(0);

  step('파일 가져오기 · 불완전한 조회 결과로는 쓰지 않음');
  await open();
  await choose('부분.txt', '미확인 내용');
  await page.route(path, async (route) => {
    const response = await route.fetch();
    await route.fulfill({ response, json: { ...await response.json(), fullSnapshot: false } });
  }, { times: 1 });
  await confirm.click();
  await expect(alert).toContainText('바뀌었습니다');
  await expect(confirm).toBeDisabled();
  await page.keyboard.press('Escape');
  expect(writes).toBe(0);

  step('파일 가져오기 · CSV 선택과 중복 클릭, 응답 유실 뒤 한 번만 저장');
  await open();
  const csv = '\uFEFF작품명,전시 공간,준비 현황\r\n"눈, 그리고 빛",중앙홀,설치 완료\r\n"겨울의 ""숲""",동쪽 전시실,운송 중\r\n새벽 호수,서쪽 전시실,\r\n';
  const chooser = page.waitForEvent('filechooser');
  await dialog.getByRole('button', { name: '파일 선택' }).click();
  await (await chooser).setFiles({ name: '전시 작품 목록.csv', mimeType: 'text/csv', buffer: Buffer.from(csv) });
  await expect(preview.getByRole('row')).toHaveCount(4);
  await expect(preview.getByRole('cell').last()).toHaveText('');
  await shot('table');
  expect(writes).toBe(0);
  const changes = [];
  await page.route(path + '/blocks', async (route) => {
    changes.push(route.request().postDataJSON().changeId);
    if (changes.length !== 1) return route.continue();
    expect((await route.fetch()).ok()).toBe(true);
    await route.abort('failed');
  });
  await confirm.evaluate((b) => { b.click(); b.click(); });
  await expect(dialog).toHaveCount(0, { timeout: 10000 });
  await saved();
  await page.unroute(path + '/blocks');
  expect(changes).toHaveLength(2);
  expect(changes[0]).toBe(changes[1]);
  const stored = await snapshot();
  expect(stored.headSeq).toBe(start + 1);
  expect(stored.blocks[0].cells).toEqual([
    ['작품명', '전시 공간', '준비 현황'], ['눈, 그리고 빛', '중앙홀', '설치 완료'],
    ['겨울의 "숲"', '동쪽 전시실', '운송 중'], ['새벽 호수', '서쪽 전시실', ''],
  ]);
  await button('실행 취소').click();
  await expect(page.locator('.doc-table')).toHaveCount(0);
  await saved();
  await button('다시 실행').click();
  await expect(page.locator('.doc-table')).toContainText('눈, 그리고 빛');
  await saved();

  step('파일 가져오기 · 모바일 마크다운 원문과 외부 요청 차단');
  await add();
  await open();
  await page.setViewportSize({ width: 390, height: 844 });
  const md = '# 전시 안내\n\n**개막일** 12월 24일\n- 도슨트 투어는 오후 2시입니다.\n- 입구에서 소책자를 받아 주세요.\n';
  await choose('관람 안내.md', md);
  await expect(preview).toHaveText(md);
  expect(await dialog.evaluate((d) => d.scrollWidth <= d.clientWidth)).toBe(true);
  await shot('markdown');
  let external = 0;
  await page.route('https://example.invalid/**', (route) => { external++; return route.abort(); });
  const source = md + '![그림](https://example.invalid/a)\n<img src="https://example.invalid/b">\n';
  await choose('안내.md', source);
  await expect(preview).toHaveText(source);
  await expect(preview.locator('img,a,strong')).toHaveCount(0);
  await confirm.click();
  await expect(dialog).toHaveCount(0);
  await saved();
  await page.setViewportSize({ width: 1280, height: 810 });
  await page.reload();
  await saved();
  const last = page.locator('.ProseMirror').last();
  expect(await last.textContent()).toBe(source);
  await expect(last.locator('img,a,strong')).toHaveCount(0);
  expect(external).toBe(0);
  await handle.click();
  await expect(menu('파일 가져오기')).toBeDisabled();
  await page.keyboard.press('Escape');

  step('파일 가져오기 · TSV 빈 값과 탭, 텍스트 줄 끝 재열기');
  await add();
  await open();
  await choose('공간.tsv', '장소\t수량\n"가\t나"\t\n\t=1+2');
  await confirm.click();
  await expect(dialog).toHaveCount(0);
  await saved();
  await add();
  await open();
  await choose('알림.txt', '  알림\r\n\r마지막 줄 🛶\n');
  await confirm.click();
  await expect(dialog).toHaveCount(0);
  await saved();
  await page.reload();
  await saved();
  const { blocks } = await snapshot();
  expect(blocks[0].cells).toEqual(stored.blocks[0].cells);
  expect(blocks[1].text).toBe(source);
  expect(blocks[2].cells).toEqual([['장소', '수량'], ['가\t나', ''], ['', '=1+2']]);
  expect(blocks[3].text).toBe('  알림\n\n마지막 줄 🛶\n');
  await expect(last).toBeEditable();

  step('파일 가져오기 · 다른 탭의 승인된 수정 보호');
  await add();
  const before = writes;
  await open();
  await choose('메모.txt', '바뀐 문서에 넣지 않음');
  await expect(confirm).toBeEnabled();
  // 같은 컨텍스트의 탭은 세션 잠금을 공유한다. 서버 경합은 별도 컨텍스트에서 확인한다.
  const second = await page.context().browser().newContext({
    locale: 'ko-KR', storageState: await page.context().storageState(),
  });
  const other = await second.newPage();
  await other.goto(page.url());
  await expect(other.locator('output')).toHaveText('저장됨');
  await other.locator('.ProseMirror').last().fill('다른 탭의 원문');
  await expect(alert).toContainText('바뀌었습니다');
  await expect(confirm).toBeDisabled();
  await dialog.getByRole('button', { name: '취소' }).click();
  await expect(last).toHaveText('다른 탭의 원문');
  expect(writes).toBe(before);

  step('파일 가져오기 · 확인 직후 다른 탭이 먼저 저장하면 가져오기만 거부');
  await add();
  await expect(other.locator('.block-handle')).toHaveCount(await page.locator('.block-handle').count());
  step('파일 가져오기 · 저장 요청 보류');
  await open();
  await choose('뒤늦은 요청.txt', '저장하지 않을 원문');
  let delayed;
  await page.route(path + '/blocks', (route) => { delayed = route; }, { times: 1 });
  await confirm.click();
  await expect.poll(() => Boolean(delayed)).toBe(true);
  step('파일 가져오기 · 보류 중 같은 문단 수정');
  await other.locator('.ProseMirror').last().fill('먼저 저장된 문장');
  await expect(other.locator('output')).toHaveText('저장됨');
  step('파일 가져오기 · 서버 순번 충돌 확인');
  const denied = await delayed.fetch();
  expect(denied.status()).toBe(409);
  step('파일 가져오기 · 충돌 처리 후 경고 확인');
  await delayed.fulfill({ response: denied });
  await expect(alert).toContainText('바뀌었습니다');
  await dialog.getByRole('button', { name: '닫기' }).click();
  await saved();
  step('파일 가져오기 · 충돌 후 원문과 편집 상태 복구');
  await expect(page.locator('.history-notice')).toContainText('다른 변경이 먼저 저장');
  await expect(last).toHaveText('먼저 저장된 문장');
  await expect(last).toBeEditable();
  await second.close();

  step('파일 가져오기 · 확인 직전 편집 권한 회수 시 요청 중단');
  await add();
  await open();
  await choose('읽기.txt', '권한이 없는 본문');
  const count = writes;
  await page.route(path, (route) => route.fulfill({ status: 403, json: { code: 'FORBIDDEN' } }), { times: 1 });
  await confirm.click();
  await expect(dialog).toHaveCount(0);
  await expect(page.locator('output')).toHaveText('연결 종료');
  expect(writes).toBe(count);
  expect((await snapshot()).blocks.at(-1).text).toBe('');
  await tableImport(page, url, step);
}
