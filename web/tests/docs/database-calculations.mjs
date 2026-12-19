import { expect } from '@playwright/test';

export async function databaseCalculations(page, mobile, address, step) {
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
  const source = '공연 일정';
  const target = '운영 업무';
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
  step('인라인 표에 숫자와 관계, 수식 생성');
  await create(source);
  await create(target);
  await row(source, '가을 음악회');
  await row(target, '무대 설치');
  await row(target, '현장 안내');
  await begin(target, 'number', '비용');
  await submit('저장');
  for (const [task, value] of [['무대 설치', '20000'], ['현장 안내', '10000']]) {
    await button(task + ' · 비용 · 비어 있음').press('Enter');
    await dialog().getByLabel('비용').fill(value);
    await submit('저장');
  }
  await begin(source, 'relation', '준비 업무');
  await select('관계를 맺을 표', target);
  await dialog().getByLabel('반대편 속성 이름').fill('관련 공연');
  await submit('저장');
  await button('가을 음악회 · 준비 업무 · 관계 편집').press('Enter');
  for (const box of await dialog().getByRole('checkbox').all()) await box.press('Space');
  await submit('저장');
  await begin(target, 'formula', '세금 포함');
  await button('참조 추가', dialog()).press('Enter');
  await select('참조 속성 $1', '비용');
  await dialog().getByLabel('계산식').fill('$1 *');
  await button('저장', dialog()).press('Enter');
  await expect(dialog().getByRole('alert')).toContainText('참조');
  // 오류 안내가 먼저 뜬다. 문서 재조회가 끝난 뒤에만 재제출한다.
  await saved();
  await dialog().getByLabel('계산식').fill('$1 * 1.1');
  await expect(button('저장', dialog())).toBeEnabled();
  await shot(page, 'formula');
  await submit('저장');
  await expect(total(table(target))).toHaveText(['22000', '11000']);
  step('관계 집계와 응답 유실 재전송');
  await begin(source, 'rollup', '총예산');
  await select('관계 속성', '준비 업무');
  await dialog().getByLabel('집계 방식').selectOption('sum');
  await select('상대 표의 숫자 속성', '세금 포함');
  await shot(page, 'rollup');
  const ids = [];
  await page.route('**/blocks', async route => {
    ids.push(route.request().postDataJSON().changeId);
    if (ids.length === 1) {
      expect((await route.fetch()).ok()).toBe(true);
      await route.abort('failed');
    } else await route.continue();
  });
  await submit('저장');
  await page.unroute('**/blocks');
  expect(ids).toHaveLength(2);
  expect(ids[0]).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i);
  expect(ids[1]).toBe(ids[0]);
  await expect(total(table(source))).toHaveText('33000');
  await panel(target).scrollIntoViewIfNeeded();
  await shot(page, 'tables');
  step('모바일 행 상세 재열기와 연결한 표의 수정 반영');
  await mobile.goto(address);
  await saved(mobile);
  await table(source, mobile).getByRole('link', { name: '가을 음악회' }).press('Enter');
  await mobile.reload();
  await saved(mobile);
  await expect(total(mobile)).toHaveText('33000');
  await shot(mobile, 'mobile');
  expect(await mobile.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await open(source);
  await button('원본 연결').press('Enter');
  await select('연결할 원본', target);
  await submit('원본 연결');
  await button('무대 설치 · 비용 · 20000').press('Enter');
  await dialog().getByLabel('비용').fill('30000');
  await submit('저장');
  await expect(total(mobile)).toHaveText('44000');
  step('두 기기에서 계산 편집 충돌 후 최신 정의 재확인');
  const targetUrl = await open(target);
  await mobile.goto(targetUrl);
  await saved(mobile);
  await button('전체 표', mobile).press('Enter');
  await header(mobile, '세금 포함').click();
  await dialog(mobile).getByLabel('계산식').fill('$1 * 9');
  await header(page, '세금 포함').click();
  await dialog().getByLabel('계산식').fill('$1 / 0');
  await submit('저장');
  await expect(button('저장', dialog(mobile))).toBeDisabled();
  await button('최신 계산으로 다시 편집', dialog(mobile)).press('Enter');
  await expect(dialog(mobile).getByLabel('계산식')).toHaveValue('$1 / 0');
  await expect(page.locator('.db-calculation-error').first()).toHaveText('0으로 나눌 수 없음');
  await dialog(mobile).getByLabel('계산식').fill('$1 * 2');
  await submit('저장', mobile);
  await expect(total(page)).toHaveText(['60000', '20000']);
  step('열 숨김이 수식과 롤업 정의·오류·값 모두에 전파');
  await mobile.goto(address);
  await saved(mobile);
  await expect(total(table(source, mobile))).toHaveText('80000');
  const limit = async mode => {
    await button('열 권한').press('Enter');
    await dialog().getByLabel('대상 열').selectOption({ label: '비용' });
    await dialog().getByLabel('열 접근 범위').selectOption(mode);
    await submit('열 권한 저장');
  };
  await limit('hidden');
  await expect(mobile.locator('body')).not.toContainText(/비용|세금 포함|총예산|80000|60000|20000/);
  await expect(table(source, mobile)).toContainText('가을 음악회');
  await limit('inherit');
  await expect(total(table(source, mobile))).toHaveText('80000');
  step('계산 속성 삭제 후 참조 오류 표시');
  await header(page, '세금 포함').click();
  await button('속성 삭제', dialog()).press('Enter');
  await submit('삭제 확인');
  await expect(table(source, mobile)).not.toContainText('총예산');
  await page.goto(address);
  await saved();
  await expect(table(source)).toContainText('참조 삭제됨');
}
