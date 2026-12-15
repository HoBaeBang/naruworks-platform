import { expect } from '@playwright/test';
import { checkPendingAccess } from './database-views.mjs';

export async function databaseSources(page, mobile, address, step) {
  const saved = (tab = page) => expect(tab.locator('output')).toHaveText('저장됨');
  const button = (name, scope = page) => scope.getByRole('button', { name, exact: true });
  const dialog = (tab = page) => tab.getByRole('dialog');
  const picker = (tab = page) => tab.getByLabel('표시할 원본');
  const table = (tab = page) => tab.getByRole('table');
  const shot = async (tab, name) => {
    if (process.env.DOCS_PAGE_SHOTS)
      await tab.screenshot({ path: process.env.DOCS_PAGE_SHOTS + '/' + name + '.png' });
  };
  const submit = async (action, tab = page) => {
    await button(action, dialog(tab)).press('Enter');
    await expect(dialog(tab)).toHaveCount(0);
    await saved(tab);
  };
  const choose = async (select, title) => {
    const option = select.getByRole('option').filter({ hasText: title });
    await select.selectOption(await option.getAttribute('value'));
  };
  const open = async (name) => {
    await page.locator('.doc-tree').getByRole('link', { name, exact: true }).click();
    await saved();
    await expect(page.locator('.doc-page-title')).toHaveText(name);
    return page.url();
  };
  const link = async (name) => {
    await button('원본 연결').press('Enter');
    await choose(dialog().getByLabel('연결할 원본'), name);
    await submit('원본 연결');
    await expect(table()).toHaveAccessibleName(name);
  };
  const add = async (name) => {
    await button('행 추가').press('Enter');
    await dialog().getByLabel('행 제목').fill(name);
    await submit('행 추가');
    await expect(table().getByRole('link', { name, exact: true })).toHaveCount(1);
  };
  const host = '축제 운영';
  const target = '공연 일정';
  const destination = '무대 배치';
  step('독립된 세 원본 준비');
  await page.setViewportSize({ width: 1340, height: 850 });
  await page.goto(address);
  await saved();
  for (const name of [host, target, destination]) {
    await button('데이터베이스 만들기').click();
    await dialog().getByLabel('데이터베이스 이름').fill(name);
    await submit('데이터베이스 만들기');
  }
  const sourceUrl = await open(target);
  await button('속성 추가').click();
  await dialog().getByLabel('속성 이름').fill('장소');
  await submit('저장');
  const hostUrl = await open(host);
  await add('현장 답사');
  step('두 원본 연결과 응답 유실, 키보드 전환 및 재열기');
  await link(destination);
  const attempts = [];
  await page.route('**/blocks', async (route) => {
    attempts.push(route.request().postDataJSON().changeId);
    if (attempts.length === 1) {
      expect((await route.fetch()).ok()).toBe(true);
      await route.abort('failed');
    } else await route.continue();
  });
  await link(target);
  await page.unroute('**/blocks');
  expect(attempts.length === 2 && attempts[0] === attempts[1]).toBe(true);
  await expect(picker().locator('option')).toHaveCount(3);
  await choose(picker(), host);
  await expect(table().getByRole('link')).toHaveText('현장 답사');
  await picker().press('2');
  await expect(table()).toHaveAccessibleName(target);
  await page.reload();
  await saved();
  await expect(table()).toHaveAccessibleName(target);

  step('연결된 표에서 행·셀 추가 후 원본 모바일과 양방향 동기화');
  await mobile.setViewportSize({ width: 390, height: 830 });
  await mobile.goto(sourceUrl);
  await saved(mobile);
  await add('가을 음악회');
  await button('가을 음악회 · 장소 · 비어 있음').press('Enter');
  await dialog().getByLabel('장소').fill('대강당');
  await submit('저장');
  await button('가을 음악회 · 장소 · 대강당', mobile).click();
  await dialog(mobile).getByLabel('장소').fill('야외 무대');
  await submit('저장', mobile);
  await expect(table().getByRole('cell').last()).toHaveText('야외 무대');
  await shot(page, 'linked');
  await mobile.goto(hostUrl);
  await saved(mobile);
  await choose(picker(mobile), target);
  await expect(table(mobile)).toHaveAccessibleName(target);
  expect(await mobile.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await shot(mobile, 'mobile');
  await table(mobile).getByRole('link').press('Enter');
  await expect(mobile.locator('.doc-page-title')).toHaveText('가을 음악회');
  await expect(mobile.locator('.db-panel dd')).toHaveText('야외 무대');
  await mobile.goto(hostUrl);
  await saved(mobile);
  await choose(picker(mobile), target);
  step('다른 기기에서 연결 이동 중 이전 초안 폐기와 기본 원본 복귀');
  await button('가을 음악회 · 장소 · 야외 무대', mobile).click();
  await dialog(mobile).getByLabel('장소').fill('승인 전');
  await button('연결 이동').click();
  await choose(dialog().getByLabel('이동할 데이터베이스'), destination);
  if (process.env.DOCS_PAGE_SHOTS)
    await dialog().screenshot({ path: process.env.DOCS_PAGE_SHOTS + '/move.png' });
  await submit('연결 이동');
  await expect(dialog(mobile)).toHaveCount(0);
  await expect(table(mobile).getByRole('link')).toHaveText('현장 답사');
  await expect(picker(mobile).locator('option')).toHaveCount(2);
  await expect.poll(() => mobile.evaluate(() => Boolean(history.state?.dbSource))).toBe(false);
  await expect(table().getByRole('link')).toHaveText('현장 답사');
  step('새 연결 페이지에서 해제하고 원본과 행이 남는지 확인');
  const destinationUrl = await open(destination);
  await choose(picker(), target);
  await expect(table().getByRole('cell').last()).toHaveText('야외 무대');
  await button('연결 해제').click();
  await submit('연결 해제');
  await expect(picker()).toHaveCount(0);
  await page.reload();
  await saved();
  await expect(picker()).toHaveCount(0);
  await open(target);
  await expect(table().getByRole('cell').last()).toHaveText('야외 무대');
  step('원본 권한 제한이 연결 표에 즉시 적용');
  await page.goto(destinationUrl);
  await saved();
  await link(target);
  await mobile.goto(destinationUrl);
  await saved(mobile);
  await choose(picker(mobile), target);
  await button('가을 음악회 · 장소 · 야외 무대', mobile).click();
  await dialog(mobile).getByLabel('장소').fill('승인 전');
  await open(target);
  await button('열 권한').click();
  await dialog().getByLabel('열 접근 범위').selectOption('hidden');
  await checkPendingAccess(mobile, () => submit('열 권한 저장'), /야외 무대/, '승인 전');
  await expect(picker(mobile).locator('option:checked')).toContainText(target);
  await expect(mobile.getByLabel('표 검색')).toBeEditable();
  await expect(dialog(mobile)).toHaveCount(0);
  await expect(table(mobile).getByRole('columnheader')).toHaveText(['제목']);
  await expect(button('연결 이동', mobile)).toHaveCount(0);
  await expect(button('연결 해제', mobile)).toHaveCount(0);
  await expect(table(mobile).getByRole('link')).toHaveText('가을 음악회');
}
