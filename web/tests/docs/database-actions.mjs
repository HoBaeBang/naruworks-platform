import { expect } from '@playwright/test';

export async function databaseActions(page, mobile, address, step) {
  const saved = (tab = page) => expect(tab.locator('output')).toHaveText('저장됨');
  const button = (name, scope = page) => scope.getByRole('button', { name, exact: true });
  const dialog = (tab = page) => tab.getByRole('dialog');
  const table = (name, tab = page) => tab.getByRole('table', { name, exact: true });
  const panel = (name, tab = page) => tab.locator('.db-inline').filter({ has: table(name, tab) });
  const shot = async (tab, name) => {
    if (process.env.DOCS_PAGE_SHOTS)
      await tab.screenshot({ path: process.env.DOCS_PAGE_SHOTS + '/' + name + '.png' });
  };
  const submit = async (action, tab = page) => {
    await saved(tab);
    const target = button(action, dialog(tab));
    await expect(target).toBeEnabled();
    await target.press('Enter');
    await expect(dialog(tab)).toHaveCount(0);
    await saved(tab);
  };
  const create = async (title) => {
    await button('데이터베이스 만들기').press('Enter');
    await dialog().getByLabel('데이터베이스 이름').fill(title);
    await dialog().getByRole('radio', { name: /인라인/ }).press('Space');
    await submit('데이터베이스 만들기');
    await expect(table(title)).toBeVisible();
  };
  const row = async (title, name) => {
    await button('행 추가', panel(title)).press('Enter');
    await dialog().getByLabel('행 제목').fill(name);
    await submit('행 추가');
    await expect(table(title).getByRole('link', { name })).toHaveCount(1);
  };
  const source = '업무 현황';
  const target = '출고 대장';
  const select = async (field, title) => {
    const picker = dialog().getByLabel(field);
    await picker.selectOption(await picker.locator('option').filter({ hasText: title }).getAttribute('value'));
  };
  const begin = async (title, kind, name) => {
    await button('속성 추가', panel(title)).press('Enter');
    await dialog().getByLabel('속성 유형').selectOption(kind);
    await dialog().getByLabel('속성 이름', { exact: true }).fill(name);
  };
  const open = async title => {
    await page.locator('.doc-tree').getByRole('link', { name: title, exact: true }).click();
    await expect(page.locator('.doc-page-title')).toHaveText(title);
    await saved();
    return page.url();
  };
  const total = tab => tab.locator('.db-calculation-value');
  const header = (tab, title) => tab.getByRole('columnheader').filter({ hasText: title }).getByRole('button');
  await page.setViewportSize({ width: 1360, height: 940 });
  await mobile.setViewportSize({ width: 390, height: 830 });
  await page.goto(address);
  await saved();

  const press = async (name, tab = page) => {
    await saved(tab);
    await expect(button(name, tab)).toBeEnabled();
    await button(name, tab).press('Enter');
  };
  step('인라인 표에서 검증 만료일 입력과 과거 날짜 오류');
  await create(source);
  await create(target);
  await row(target, '포장 점검');
  await begin(target, 'verification', '검수');
  await submit('저장');
  await press('포장 점검 · 검수 · 미검증');
  const date = dialog().getByLabel('만료일 (KST)');
  await expect(button('검증하기')).toBeDisabled();
  await date.fill('2001-03-01');
  await press('검증하기');
  await expect(dialog().getByRole('alert')).toContainText('오늘');
  await saved();
  await date.fill('2099-03-01');
  await submit('검증하기');
  await expect(table(target)).toContainText('2099-03-01 KST');
  step('다른 시간대 기기의 행 상세 재열기와 검증 취소');
  await mobile.goto(address);
  await saved(mobile);
  expect(await mobile.evaluate(() => Intl.DateTimeFormat().resolvedOptions().timeZone)).toBe('America/Los_Angeles');
  await table(target, mobile).getByRole('link', { name: '포장 점검' }).press('Enter');
  await expect(mobile.locator('.doc-page-title')).toHaveText('포장 점검');
  await mobile.reload();
  await saved(mobile);
  await press('포장 점검 · 검수 · 검증 완료', mobile);
  await expect(dialog(mobile)).toContainText('2099-03-01 KST');
  await dialog(mobile).getByLabel('만료일 (KST)').fill('2099-03-02');
  await shot(mobile, 'verification');
  await press('검증 취소', mobile);
  await expect(dialog(mobile)).toHaveCount(0);
  await expect(table(target)).toContainText('검증 취소됨');
  await press('포장 점검 · 검수 · 검증 취소됨');
  await date.fill('2099-03-02');
  await submit('검증하기');
  await expect(mobile.locator('.db-panel')).toContainText('2099-03-02');
  // 날짜 경계만 모의한다. 승인 순번이 그대로인데도 서버에 다시 묻는지 본다.
  let reads = 0;
  const url = /\/api\/v1\/docs\/documents\/[^/]+\?pageId=/;
  await mobile.route(url, async route => {
    const response = await route.fetch();
    const json = await response.json();
    const record = Object.values(json.pages.find(p => p.verifications).verifications)[0];
    if (++reads === 1) record.remainingMs = 600;
    else { record.expired = true; delete record.remainingMs; }
    await route.fulfill({ response, json });
  });
  await mobile.reload();
  await expect(mobile.locator('.db-panel')).toContainText('만료됨');
  expect(reads).toBeGreaterThanOrEqual(2);
  await mobile.unroute(url);
  await mobile.reload();
  await expect(mobile.locator('.db-panel')).toContainText('검증 완료');
  step('버튼에서 현재 행 수정과 수식 전파');
  await begin(target, 'number', '출고량');
  await submit('저장');
  await begin(target, 'formula', '두 배');
  await press('참조 추가');
  await select('참조 속성 $1', '출고량');
  await dialog().getByLabel('계산식').fill('$1 * 2');
  await submit('저장');
  await begin(target, 'button', '반영');
  await select('버튼 동작', '출고량');
  await dialog().getByLabel('변경할 값').fill('3581');
  await shot(page, 'button');
  await submit('저장');
  const run = '포장 점검 · 반영 · 실행';
  await press(run);
  await expect(dialog()).toContainText('출고량 → 3581');
  await page.route('**/blocks', route => route.fulfill({
    status: 422, json: { code: 'INVALID_PROPERTY', message: '실행 실패' },
  }), { times: 1 });
  await press('실행 확인');
  await expect(dialog().getByRole('alert')).toContainText('처리하지 못했습니다');
  await saved();
  await submit('실행 확인');
  await expect(total(mobile)).toHaveText('7162');
  await expect(table(target)).toContainText('실행 완료');
  step('연결한 표의 행 상세와 다른 기기의 권한 회수');
  await open(source);
  await press('원본 연결');
  await select('연결할 원본', target);
  await submit('원본 연결');
  await press(run);
  await dialog().locator('summary').press('Enter');
  await expect(dialog()).toContainText('값 설정 완료');
  await shot(page, 'history');
  await page.keyboard.press('Escape'); await expect(dialog()).toHaveCount(0);
  await press(run);
  await submit('실행 확인');
  await open(target);
  await press(run, mobile);
  const limit = async mode => {
    await press('열 권한');
    await dialog().getByLabel('대상 열').selectOption({ label: '출고량' });
    await dialog().getByLabel('열 접근 범위').selectOption(mode);
    await submit('열 권한 저장');
  };
  await limit('hidden');
  await expect(dialog(mobile)).toHaveCount(0);
  await expect(mobile.locator('body')).not.toContainText(/출고량|3581|7162|실행 완료/);
  await limit('inherit');
  await expect(total(mobile)).toHaveText('7162');
  step('열린 확인창의 설정 변경과 일시중지');
  await press(run, mobile);
  await header(page, '반영').click();
  await select('버튼 동작', '새 행 만들기');
  await dialog().getByLabel('새 행 제목').fill('배송 준비');
  await dialog().getByLabel('실행 일시중지').press('Space');
  await submit('저장');
  await expect(button('실행 확인', mobile)).toBeDisabled();
  await mobile.keyboard.press('Escape'); await expect(dialog(mobile)).toHaveCount(0);
  await press('포장 점검 · 반영 · 일시중지', mobile);
  await expect(button('실행 확인', mobile)).toBeDisabled();
  await mobile.keyboard.press('Escape'); await expect(dialog(mobile)).toHaveCount(0);
  await header(page, '반영').click();
  await dialog().getByLabel('실행 일시중지').press('Space');
  await submit('저장');
  step('모바일에서 응답 유실 재전송과 한 번만 행 생성');
  await press(run, mobile);
  await expect(dialog(mobile)).toContainText('배송 준비');
  await shot(mobile, 'mobile');
  expect(await mobile.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  const ids = [];
  await mobile.route('**/blocks', async route => {
    ids.push(route.request().postDataJSON().changeId);
    if (ids.length === 1) {
      expect((await route.fetch()).ok()).toBe(true);
      await route.abort('failed');
    } else await route.continue();
  });
  await submit('실행 확인', mobile);
  await mobile.unroute('**/blocks');
  expect(ids).toHaveLength(2);
  expect(ids[0]).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i);
  expect(ids[1]).toBe(ids[0]);

  await expect(page.getByRole('table').getByRole('link', { name: '배송 준비' })).toHaveCount(1);
  await page.reload();
  await saved();
  await expect(page.getByRole('table').getByRole('link', { name: '배송 준비' })).toHaveCount(1);
  await press(run);
  await dialog().locator('summary').press('Enter');
  await expect(dialog()).toContainText('행 생성 완료');
  await page.keyboard.press('Escape'); await expect(dialog()).toHaveCount(0);
  await header(page, '반영').click();
  await press('속성 삭제');
  await submit('삭제 확인');
  await expect(mobile.locator('.db-panel')).not.toContainText('반영');
}
