import { expect } from '@playwright/test';
import { viewControls, whileCheckingAccess } from './database-views.mjs';

export async function databaseTasks(page, mobile, address, step) {
  const { source, saved, dialog, panel, table, press, submit, field, add, open, shot } = viewControls(page);
  const tasks = (tab = page) => tab.locator('.db-tasks');
  const related = (name, tab = page) => tasks(tab).getByRole('link', { name, exact: true });
  const [first, second, third] = ['전시 기획', '도록 편집', '인쇄와 제본'];
  await page.setViewportSize({ width: 1360, height: 940 });
  await mobile.setViewportSize({ width: 390, height: 844 });
  step('인라인 표에서 기간과 세 작업 만들기');
  await page.goto(address);
  await saved();
  await add(source);
  await press('속성 추가', page, panel());
  await dialog().getByLabel('속성 유형').selectOption('dateRange');
  await dialog().getByLabel('속성 이름', { exact: true }).fill('진행 기간');
  await submit('저장');
  for (const [name, from, to] of [[first, '26', '28'], [second, '20', '21'], [third, '20', '22']]) {
    await press('행 추가', page, panel());
    await dialog().getByLabel('행 제목').fill(name);
    await submit('행 추가');
    await press(name + ' · 진행 기간 · 비어 있음', page, table());
    await dialog().getByLabel('시작일').fill('2028-02-' + from);
    await dialog().getByLabel('종료일').fill('2028-02-' + to);
    await submit('저장');
  }
  const url = await open(source);
  const detail = async title => {
    await table().getByRole('link', { name: title, exact: true }).press('Enter');
    await expect(page.locator('.doc-page-title')).toHaveText(title);
    await saved();
  };
  const pick = async (kind, title, tab = page) => {
    await press('작업 연결', tab, tasks(tab));
    await dialog(tab).getByLabel('작업 관계').selectOption(kind);
    await dialog(tab).getByLabel('연결할 행').selectOption({ label: title });
  };
  const link = async (kind, title) => {
    await pick(kind, title);
    await submit('작업 연결');
  };
  await detail(second);
  step('상위 작업과 선행 관계 독립 편집·응답 유실 뒤 재전송');
  await link('parent', first);
  await mobile.goto(page.url());
  await saved(mobile);
  await expect(related(first, mobile)).toHaveCount(1);
  const attempts = [];
  await page.route('**/blocks', async route => {
    attempts.push(route.request().postDataJSON().changeId);
    if (attempts.length === 1) {
      expect((await route.fetch()).ok()).toBe(true);
      await route.abort('failed');
    } else await route.continue();
  });
  await link('predecessor', first);
  await page.unroute('**/blocks');
  expect(attempts).toHaveLength(2);
  expect(new Set(attempts).size).toBe(1);
  await expect(related(first, mobile)).toHaveCount(2);
  await expect(mobile.locator('.db-panel')).toContainText('2028-02-29 – 2028-03-01');
  await press('상위 작업 · ' + first + ' · 연결 해제');
  await expect(related(first, mobile)).toHaveCount(1);
  await link('parent', first);
  await link('child', third);
  await pick('successor', third);
  await expect(dialog()).toContainText('가장 늦게 끝나는');
  await shot(page, 'connect');
  await submit('작업 연결');
  await expect(related(third, mobile)).toHaveCount(2);
  await shot(page, 'detail');
  await related(third).first().press('Enter');
  await expect(page.locator('.doc-page-title')).toHaveText(third);
  await expect(page.locator('.db-panel')).toContainText('2028-03-02 – 2028-03-04');
  await press('선행 작업 · ' + second + ' · 연결 해제');
  await expect(related(third, mobile)).toHaveCount(1);
  await link('predecessor', second);
  await expect(related(third, mobile)).toHaveCount(2);
  step('순환 추가를 거절하고 기존 연결 유지');
  await pick('successor', first);
  await press('작업 연결', page, dialog());
  await expect(dialog().getByRole('alert')).toContainText('순환');
  await page.keyboard.press('Escape');
  await expect(related(first)).toHaveCount(0);
  await expect(related(second)).toHaveCount(2);
  step('캘린더와 타임라인에서 연쇄 이동하고 행 상세와 대조');
  await page.goto(url);
  await saved();
  for (const [layout, start, expected] of [['calendar', '2028-02-28', '2028-03-02 – 2028-03-03'],
    ['timeline', '2028-03-05', '2028-03-08 – 2028-03-09']]) {
    await field('보기 형식').selectOption(layout);
    await panel().getByLabel('표시 월').fill('2028-02');
    await panel().getByRole('button', { name: first + ' · 일정 이동' }).first().press('Enter');
    await expect(dialog()).toContainText('가장 늦게 끝나는');
    await dialog().getByLabel('새 시작일').fill(start);
    await submit('이동 확인');
    await expect(mobile.locator('.db-panel')).toContainText(expected);
  }
  await expect(panel().locator('.db-time-line').filter({ hasText: third }).locator('.db-time-bar')).toHaveCSS('grid-column-start', '10');
  await panel().locator('.db-schedule').evaluate(el => el.scrollIntoView({ block: 'center' }));
  await shot(page, 'timeline');
  step('모바일 터치·영어·다크 모드');
  await press('회원 메뉴', mobile);
  const profile = '**/api/v1/account/profile';
  const dark = mobile.waitForResponse(profile);
  await press('어둡게', mobile);
  expect((await dark).ok()).toBe(true);
  await expect(mobile.locator('html')).toHaveAttribute('data-theme', 'dark');
  const english = mobile.waitForResponse(profile);
  await press('EN', mobile);
  expect((await english).ok()).toBe(true);
  await expect(mobile.locator('output')).toHaveText('Saved');
  await mobile.keyboard.press('Escape');
  await expect(tasks(mobile)).toContainText('Predecessor');
  expect(await mobile.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await shot(mobile, 'mobile');
  await tasks(mobile).getByRole('button', { name: 'Link task' }).tap();
  await expect(dialog(mobile)).toContainText('Sync dates by');
  await mobile.keyboard.press('Escape');
  await mobile.getByRole('button', { name: 'Account menu' }).click();
  await mobile.getByRole('button', { name: '한국어' }).click();
  await saved(mobile);
  await mobile.keyboard.press('Escape');
  step('열과 행 회수 중 초안·작업 연결 가림');
  await pick('predecessor', third, mobile);
  await press('열 권한');
  await dialog().getByLabel('대상 열').selectOption({ label: '진행 기간' });
  await dialog().getByLabel('열 접근 범위').selectOption('hidden');
  await whileCheckingAccess(mobile, () => submit('열 권한 저장'), async () => {
    await expect(tasks(mobile)).toHaveCount(0);
    await expect(dialog(mobile)).toHaveCount(0);
  });
  await expect(related(first, mobile)).toHaveCount(1);
  await expect(tasks(mobile)).not.toContainText('진행 기간');
  await press('행 권한');
  await dialog().getByLabel('대상 행').selectOption({ label: '1 · ' + first });
  await dialog().getByLabel('행 접근 범위').selectOption('hidden');
  await submit('행 권한 저장');
  await expect(related(first, mobile)).toHaveCount(0);
  await expect(related(third, mobile)).toHaveCount(1);
  await expect(mobile.locator('body')).not.toContainText(first);
}
