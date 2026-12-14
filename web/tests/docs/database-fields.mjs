import { expect } from '@playwright/test';

export async function databaseFields(page, editor, address, step) {
  const saved = (tab = page) => expect(tab.locator('output')).toHaveText('저장됨');
  const button = (name, tab = page) => tab.getByRole('button', { name, exact: true });
  const dialog = (tab = page) => tab.getByRole('dialog');
  const modal = dialog();
  const cell = (name, tab = page) => tab.getByRole('button', { name: '봄 음악회 · ' + name + ' ·' });
  const save = async (tab = page) => {
    await button('저장', dialog(tab)).click();
    await expect(dialog(tab)).toHaveCount(0);
    await saved(tab);
  };
  const shot = async (name, locator) => {
    if (process.env.DOCS_PAGE_SHOTS)
      await locator.screenshot({ path: process.env.DOCS_PAGE_SHOTS + '/' + name + '.png' });
  };
  const names = ['공연일', '예매 기간', '공연 안내', '문의처', '안내 전화'];
  const kinds = ['date', 'dateRange', 'url', 'email', 'phone'];
  const email = (local) => [local, 'example.invalid'].join('@');
  const initial = ['2028-02-29', '2028-02-01/2028-02-29', 'https://example.invalid/일정',
    email('Test+Event'), ['000', '0000', '0000'].join('-')];
  const updated = ['2032-02-29', '2032-02-29/2032-02-29', 'http://example.invalid/path?q=1#week',
    email('Tour.Team'), ['+000', '(00)', '0000-0000'].join(' ')];
  let external = false;
  for (const [tab, timezoneId] of [[page, 'Asia/Seoul'], [editor, 'America/Los_Angeles']]) {
    const cdp = await tab.context().newCDPSession(tab);
    await cdp.send('Emulation.setTimezoneOverride', { timezoneId });
    await tab.route('**/*', (route) => {
      const host = new URL(route.request().url()).hostname;
      if (host !== 'example.invalid') return route.continue();
      external = true;
      return route.abort();
    });
  }
  const fill = async (i, value, tab = page) => {
    const form = dialog(tab);
    if (i === 1) {
      const [start, end] = value.split('/');
      await form.getByLabel('시작일').fill(start);
      await form.getByLabel('종료일').fill(end);
    } else {
      await form.getByLabel(names[i], { exact: true }).fill(value);
    }
  };
  const verify = async (values, tab) => {
    for (const [i, v] of values.entries()) {
      const text = i === 1 ? v.replace('/', ' – ') : v;
      await expect.poll(async () => (await cell(names[i], tab).textContent()) === text).toBe(true);
    }
  };
  step('표에 일정과 연락처 속성 추가');
  await page.setViewportSize({ width: 1280, height: 820 });
  await page.goto(address);
  await saved();
  await button('데이터베이스 만들기').click();
  await modal.getByLabel('데이터베이스 이름').fill('공연 일정');
  await button('데이터베이스 만들기', modal).click();
  await page.locator('.doc-tree').getByText('공연 일정').click();
  await saved();
  const source = page.url();
  await button('행 추가').click();
  await modal.getByLabel('행 제목').fill('봄 음악회');
  await button('행 추가', modal).click();
  await saved();
  const add = async (i) => {
    const kind = kinds[i];
    await button('속성 추가').click();
    await modal.getByLabel('속성 유형').selectOption(kind);
    await modal.getByLabel('속성 이름').fill(names[i]);
    await save();
  };
  await add(0);
  await add(1);
  step('역전 기간과 잘못된 주소·연락처 거부, 합성값 저장');
  for (const [i, v] of initial.entries()) {
    if (i > 1) await add(i);
    await cell(names[i]).click();
    if (i > 0) {
      const invalid = ['', '2028-03-01/2028-02-29', 'javascript:void(0)', email('a..b'), '++000'][i];
      await fill(i, invalid);
      await expect(button('저장', modal)).toBeDisabled();
      await expect(modal.getByRole('alert')).toBeVisible();
      expect((await modal.getByRole('alert').textContent()).includes(invalid)).toBe(false);
      if (i === 1) await shot('range', modal);
    }
    await fill(i, v);
    await save();
    // 연락처를 입력하기 전에만 화면을 캡처한다.
    if (i === 1) await shot('table', page.locator('.db-panel'));
  }
  await page.reload();
  await saved();
  await verify(initial, page);
  await expect(page.locator('.db-panel td:not(:first-child) a')).toHaveCount(0);
  step('다른 시간대의 모바일 행 상세에서 값 확인·수정·재열기');
  await editor.setViewportSize({ width: 390, height: 820 });
  await editor.goto(source);
  await saved(editor);
  await editor.getByRole('table').getByRole('link').click();
  await saved(editor);
  await verify(initial, editor);
  for (const [i, v] of updated.entries()) {
    await cell(names[i], editor).click();
    await fill(i, v, editor);
    await save(editor);
  }
  await editor.reload();
  await saved(editor);
  await verify(updated, editor);
  await verify(updated, page);
  expect(await editor.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  step('동시 편집 중 초안 보존과 최신 값 확인');
  await cell(names[3], editor).click();
  const draft = email('Draft');
  await fill(3, draft, editor);
  await cell(names[3]).click();
  await fill(3, initial[3]);
  await save();
  const other = dialog(editor);
  const review = button('최신 내용 확인 후 입력 유지', other);
  await expect(review).toBeEnabled();
  await expect(button('저장', other)).toBeDisabled();
  expect((await other.getByLabel('현재 저장된 값').inputValue()) === initial[3]).toBe(true);
  await review.click();
  expect((await other.getByLabel(names[3]).inputValue()) === draft).toBe(true);
  await save(editor);
  await verify(updated.with(3, draft), page);
  step('열 숨김 시 연락처 초안 폐기');
  await cell(names[3], editor).click();
  await fill(3, updated[3], editor);
  await button('열 권한').click();
  await modal.getByLabel('대상 열').selectOption({ label: names[3] });
  await modal.getByLabel('열 접근 범위').selectOption('hidden');
  await button('열 권한 저장', modal).click();
  await expect(editor.getByText(/열 권한이 적용되어 있습니다/)).toBeVisible();
  await expect(cell(names[4], editor)).toBeEnabled();
  await expect(other).toHaveCount(0);
  await expect(cell(names[3], editor)).toHaveCount(0);
  expect((await editor.locator('body').textContent()).includes(draft)).toBe(false);
  step('표와 행 상세에서 값 지우기, 속성 개명과 삭제');
  for (const i of [3, 4, 2, 0, 1]) {
    const name = names[i];
    step(name + ' 값 지우기');
    const tab = i === 3 ? page : editor;
    await cell(name, tab).click();
    const clear = button('값 지우기', dialog(tab));
    if (i === 3) {
      // 숨긴 셀은 화면에 표시되지 않으므로 열린 행의 증분 응답 순번으로 반영을 확인한다.
      const approval = page.waitForResponse('**/blocks').then(async (response) => {
        expect(response.ok()).toBe(true);
        return (await response.json()).seq;
      });
      const synced = editor.waitForResponse(async (response) => {
        const url = new URL(response.url());
        if (!response.ok() || !url.searchParams.has('afterSeq') || !url.pathname.includes('/docs/documents/'))
          return false;
        const snapshot = await response.json();
        return snapshot.headSeq >= await approval;
      });
      await Promise.all([clear.click(), approval, synced]);
      await expect(cell(names[4], editor)).toBeEnabled();
      await expect(cell(name, editor)).toHaveCount(0);
    } else {
      await clear.click();
    }
    await expect(dialog(tab)).toHaveCount(0);
    await expect(cell(name)).toHaveText('비어 있음');
    if (i === 2) {
      await expect(cell(name, editor)).toHaveText('비어 있음');
      await shot('mobile', editor.locator('.db-panel'));
    }
  }
  await page.reload();
  await saved();
  await page.setViewportSize({ width: 390, height: 820 });
  await page.getByRole('table').getByRole('link').click();
  await saved();
  for (const name of names) await expect(cell(name)).toHaveText('비어 있음');
  await page.goto(source);
  await saved();
  await button(names[0]).click();
  await modal.getByLabel('속성 이름').fill('행사일');
  await save();
  await button('행사일').click();
  await button('속성 삭제', modal).click();
  await button('삭제 확인', modal).click();
  await expect(button('행사일')).toHaveCount(0);
  expect(external).toBe(false);
}
