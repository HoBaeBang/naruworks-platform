import { expect } from '@playwright/test';

export async function databaseLocations(page, editor, address, step) {
  const saved = (tab = page) => expect(tab.locator('output')).toHaveText('저장됨');
  const button = (name, tab = page) => tab.getByRole('button', { name, exact: true });
  const dialog = (tab = page) => tab.getByRole('dialog');
  const modal = dialog();

  const shot = async (name, locator) => {
    if (process.env.DOCS_PAGE_SHOTS)
      await locator.screenshot({ path: process.env.DOCS_PAGE_SHOTS + '/' + name + '.png' });
  };
  const save = async (tab = page) => {
    await button('저장', dialog(tab)).click();
    await expect(dialog(tab)).toHaveCount(0);
    await saved(tab);
  };
  const add = async (kind, name) => {
    await button('속성 추가').click();
    await modal.getByLabel('속성 유형').selectOption(kind);
    await modal.getByLabel('속성 이름').fill(name);

    await save();
  };
  const row = async (name) => {
    await button('행 추가').click();
    await modal.getByLabel('행 제목').fill(name);
    await button('행 추가', modal).click();
    await expect(modal).toHaveCount(0);
    await saved();
  };
  step('위치와 장소 열 생성');
  let external = false;
  for (const tab of [page, editor]) {
    await tab.route(/^https?:/, (route) => {
      if (new URL(route.request().url()).origin === new URL(address).origin) return route.continue();
      external = true;
      return route.abort();
    });
  }
  await page.setViewportSize({ width: 1280, height: 820 });
  await page.goto(address);
  await saved();
  await button('데이터베이스 만들기').click();
  await modal.getByLabel('데이터베이스 이름').fill('공연 일정');
  await button('데이터베이스 만들기', modal).click();
  await page.locator('.doc-tree').getByText('공연 일정').click();
  await saved();
  const source = page.url();
  await row('봄 음악회');
  await add('location', '집결 지점');
  await add('place', '공연장');
  const cell = (name, tab = page) => tab.getByRole('button', { name: '봄 음악회 · ' + name + ' ·' });
  const fill = async (form, lat, lon) => {
    await form.getByLabel('위도').fill(lat);
    await form.getByLabel('경도').fill(lon);
  };
  step('한쪽 좌표와 범위 밖 소수를 거부하고 영점과 한글 이름 저장');
  await cell('집결 지점').click();
  for (const [lat, lon] of [['0', ''], ['0','180.00000000000000001'], ['1e-3', '0']]) {
    await fill(modal, lat, lon);
    await expect(button('저장', modal)).toBeDisabled();
    await expect(modal.getByRole('alert')).toBeVisible();
  }
  await fill(modal, '0', '0');
  await save();
  await cell('공연장').click();
  await modal.getByLabel('장소명').fill('봄빛, 소극장');
  await save();
  await page.reload();
  await saved();
  await expect(cell('집결 지점')).toHaveText('0, 0');
  await expect(cell('공연장')).toHaveText('봄빛, 소극장');
  step('모바일 행 상세에서 음수와 범위 양 끝 입력');
  await editor.setViewportSize({ width: 390, height: 820 });
  await editor.goto(source);
  await saved(editor);
  await editor.getByRole('table').getByRole('link').click();
  await saved(editor);
  const other = dialog(editor);
  await cell('집결 지점', editor).click();
  await fill(other, '-90', '180');
  await save(editor);
  await cell('공연장', editor).click();
  await fill(other, '90.0', '');
  await expect(button('저장', other)).toBeDisabled();
  await fill(other, '90.0', '-180');
  await shot('mobile', other);
  await save(editor);
  await editor.reload();
  await saved(editor);
  for (const tab of [page, editor]) {
    await expect(cell('집결 지점', tab)).toHaveText('-90, 180');
    await expect(cell('공연장', tab)).toHaveText('봄빛, 소극장 · 90.0, -180');
  }
  expect(await editor.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await shot('table', page.locator('.db-panel'));
  step('동시 변경 중 장소 초안 보존과 좌표만 지우기');
  await cell('공연장', editor).click();
  await other.getByLabel('장소명').fill('여름 극장');
  await fill(other, '', '');
  await cell('공연장').click();
  await modal.getByLabel('장소명').fill('가을 극장');
  await save();
  await expect(button('최신 내용 확인 후 입력 유지', other)).toBeEnabled();
  await expect(button('저장', other)).toBeDisabled();
  await expect(other.getByLabel('현재 저장된 값')).toHaveValue('가을 극장 · 90.0, -180');
  await button('최신 내용 확인 후 입력 유지', other).click();
  await save(editor);
  await expect(cell('공연장')).toHaveText('여름 극장');
  step('편집 중 열 숨김으로 초안 폐기');
  await cell('공연장', editor).click();
  await other.getByLabel('장소명').fill('겨울 극장');
  await button('열 권한').click();
  await modal.getByLabel('대상 열').selectOption({ label: '공연장' });
  await modal.getByLabel('열 접근 범위').selectOption('hidden');
  await button('열 권한 저장', modal).click();
  await expect(editor.getByText(/열 권한이 적용되어 있습니다/)).toBeVisible();
  await expect(other).toHaveCount(0);
  await expect(cell('공연장', editor)).toHaveCount(0);
  step('두 속성의 값 지우기와 열 개명·삭제');
  for (const name of ['집결 지점', '공연장']) {
    await cell(name).click();
    await button('값 지우기', modal).click();
    await expect(cell(name)).toHaveText('비어 있음');
    await button(name).click();
    await modal.getByLabel('속성 이름').fill('새 ' + name);
    await save();
    await button('새 ' + name).click();
    await button('속성 삭제', modal).click();
    await button('삭제 확인', modal).click();
    await expect(button('새 ' + name)).toHaveCount(0);
  }
  expect(external).toBe(false);
}
