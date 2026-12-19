import { expect } from '@playwright/test';

export async function tableImport(page, url, step) {
  const button = (name) => page.getByRole('button', { name, exact: true });
  const saved = () => expect(page.locator('output')).toHaveText('저장됨', { timeout: 10000 });
  const dialog = page.getByRole('dialog', { name: '파일에서 행 추가' });
  const mode = dialog.getByRole('combobox', { name: '파일 첫 행' });
  const target = (n) => dialog.getByRole('combobox', { name: '파일 ' + n + '열의 대상 열' });
  const confirm = dialog.getByRole('button', { name: '행 추가', exact: true });
  const preview = dialog.getByRole('region', { name: '미리보기' });
  const alert = dialog.getByRole('alert');
  const open = async (name = '파일에서 행 추가') => {
    await page.locator('.block-handle').first().click();
    await page.getByRole('menuitem', { name, exact: true }).click();
  };
  const choose = (name, data) => page.locator('.doc-file-import input[type=file]').setInputFiles({
    name, mimeType: 'text/plain', buffer: Buffer.from(data),
  });
  const shot = async (name) => {
    if (process.env.TABLE_IMPORT_SHOTS)
      await page.screenshot({ path: process.env.TABLE_IMPORT_SHOTS + '/' + name + '.png' });
  };
  step('표 행 추가 · 기존 일반 표 준비');
  await page.goto(url + '/docs');
  const title = page.getByRole('textbox', { name: '문서 제목' });
  await title.fill('도자기 공방 재고');
  await button('문서 만들기').click();
  await saved();
  const path = url + '/api/v1/docs/documents/' + page.url().split('/').pop();
  const read = async () => (await page.request.get(path)).json();
  const cells = async () => (await read()).blocks[0].cells;
  await open('파일 가져오기');
  await choose('목록.csv', '품명,관리 번호,수량\n백자 화병,0001,3');
  await button('가져오기').click();
  await expect(page.locator('.doc-table')).toContainText('백자 화병');
  await saved();
  const original = await cells();
  const requests = [];
  page.on('request', (request) => {
    if (request.url() === path + '/blocks') requests.push(request.postDataJSON().changeId);
  });

  step('표 행 추가 · 미승인 제목, 손상, 빈 제목, 중복과 누락 차단');
  await title.fill('저장 전');
  await open();
  await expect(button('파일 선택')).toBeDisabled();
  await page.keyboard.press('Escape');
  await expect(title).toHaveValue('저장 전');
  await title.fill('도자기 공방 재고');
  await open();
  await choose('메모.md', '# 안내');
  await expect(alert).toContainText('CSV·TSV');
  await choose('깨짐.csv', '품명,번호\n"미완,01');
  await expect(alert).toContainText('따옴표');
  for (const data of ['품명,품명\n가,나', '품명,\n가,나']) {
    await choose('제목.csv', data);
    await mode.selectOption('header');
    await expect(alert).toContainText('비어 있거나 중복');
    await expect(confirm).toBeDisabled();
  }

  step('표 행 추가 · 순서 변경, 열 이름 연결, 결과 미리보기와 취소');
  const file = '수량,제품,관리 번호\r\n12,"청자, 작은 접시",0002\r\n,자기 찻잔,0003\r\n6,달항아리,0004';
  const map = async () => {
    await choose('입고 목록.csv', file);
    await expect(confirm).toBeDisabled();
    await mode.selectOption('header');
    await expect(target(1)).toHaveValue('2');
    await expect(target(2)).toHaveValue('-1');
    await expect(confirm).toBeDisabled();
    await target(2).selectOption('2');
    await expect(alert).toContainText('두 번');
    await expect(confirm).toBeDisabled();
    await target(2).selectOption('0');
    await expect(confirm).toBeEnabled();
  };
  await map();
  await expect(preview.getByRole('columnheader')).toHaveText(original[0]);
  await expect(preview.getByRole('cell')).toHaveText([
    '청자, 작은 접시', '0002', '12', '자기 찻잔', '0003', '', '달항아리', '0004', '6',
  ]);
  await expect(dialog.getByRole('status')).toContainText('총 5행');
  await page.mouse.move(1, 1);
  await shot('desktop');
  await page.setViewportSize({ width: 390, height: 844 });
  expect(await dialog.evaluate((d) => d.scrollWidth <= d.clientWidth)).toBe(true);
  await shot('mobile');
  await page.keyboard.press('Escape');
  await expect(page.locator('.doc-table')).toBeFocused();
  await page.setViewportSize({ width: 1280, height: 810 });
  expect(requests).toHaveLength(0);
  expect(await cells()).toEqual(original);

  step('표 행 추가 · 같은 순번으로 셀이 달라진 조회도 차단');
  await open();
  await map();
  await page.route(path, async (route) => {
    const response = await route.fetch();
    const data = await response.json();
    data.blocks[0].cells[1][0] = '다른 내용';
    await route.fulfill({ response, json: data });
  }, { times: 1 });
  await confirm.click();
  await expect(alert).toContainText('바뀌었습니다');
  await page.keyboard.press('Escape');
  expect(requests).toHaveLength(0);

  step('표 행 추가 · 응답 유실, 이중 클릭, 재열기와 한 번에 실행 취소');
  const before = (await read()).headSeq;
  await open();
  await map();
  await page.route(path + '/blocks', async (route) => {
    expect((await route.fetch()).ok()).toBe(true);
    await route.abort('failed');
  }, { times: 1 });
  await confirm.evaluate((b) => { b.click(); b.click(); });
  await expect(dialog).toHaveCount(0, { timeout: 10000 });
  await saved();
  expect(requests).toHaveLength(2);
  expect(requests[0]).toBe(requests[1]);
  expect((await read()).headSeq).toBe(before + 1);
  await page.reload();
  await saved();
  const merged = [...original, ['청자, 작은 접시', '0002', '12'], ['자기 찻잔', '0003', ''], ['달항아리', '0004', '6']];
  expect(await cells()).toEqual(merged);
  await button('실행 취소').click();
  await expect(page.locator('.doc-table tr')).toHaveCount(2);
  await saved();
  expect(await cells()).toEqual(original);
  await button('다시 실행').click();
  await expect(page.locator('.doc-table tr')).toHaveCount(5);
  await saved();

  step('표 행 추가 · 제목 없는 TSV의 첫 행과 빈 값, 수식 원문 유지');
  await open();
  await choose('품목.tsv', '005\t=2+3\n\t한글');
  await mode.selectOption('data');
  await target(1).selectOption('1');
  await target(2).selectOption('0');
  await confirm.click();
  await expect(dialog).toHaveCount(0);
  await saved();
  expect(await cells()).toEqual([...merged, ['=2+3', '005', ''], ['한글', '', '']]);

  step('표 행 추가 · 다른 탭에서 표를 수정하면 이전 연결 무효화');
  // 별도 컨텍스트를 사용해 두 저장 요청이 브라우저 잠금에서 직렬화되지 않게 한다.
  const second = await page.context().browser().newContext({
    locale: 'ko-KR', storageState: await page.context().storageState(),
  });
  const other = await second.newPage();
  await other.goto(page.url());
  await expect(other.locator('output')).toHaveText('저장됨');
  const n = requests.length;
  await open();
  await map();
  await other.locator('.doc-table').getByText('백자 화병').click();
  await other.getByRole('textbox', { name: '2행 1열' }).fill('다른 탭의 변경');
  await other.getByRole('button', { name: '표 저장' }).click();
  await expect(alert).toContainText('바뀌었습니다');
  await expect(confirm).toBeDisabled();
  await page.keyboard.press('Escape');
  await expect(page.locator('.doc-table')).toContainText('다른 탭의 변경');
  expect(requests).toHaveLength(n);
  expect(await cells()).toHaveLength(7);

  step('표 행 추가 · 확인 직후 먼저 승인된 셀 변경은 409 이후에도 보존');
  await open();
  await map();
  let delayed;
  await page.route(path + '/blocks', (route) => { delayed = route; }, { times: 1 });
  await confirm.click();
  await expect.poll(() => Boolean(delayed)).toBe(true);
  await expect(mode).toBeDisabled();
  await other.locator('.doc-table').getByText('다른 탭의 변경').click();
  await other.getByRole('textbox', { name: '2행 1열' }).fill('먼저 승인된 값');
  await other.getByRole('button', { name: '표 저장' }).click();
  await expect(other.locator('.doc-table')).toContainText('먼저 승인된 값');
  const denied = await delayed.fetch();
  expect(denied.status()).toBe(409);
  await delayed.fulfill({ response: denied });
  await expect(alert).toContainText('바뀌었습니다');
  await page.keyboard.press('Escape');
  await saved();
  await expect(page.locator('.doc-table')).toContainText('먼저 승인된 값');
  expect(requests).toHaveLength(n + 1);
  expect(await cells()).toHaveLength(7);
  await second.close();
}
