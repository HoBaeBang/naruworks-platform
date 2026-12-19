import { expect } from '@playwright/test';
import { viewControls, whileCheckingAccess } from './database-views.mjs';

export async function databaseSprints(page, mobile, address, step) {
  const { source, host, saved, dialog, panel, table, press, submit, add, open, shot } = viewControls(page);
  const board = (tab = page) => panel(tab).locator('.db-sprints');
  const choose = (name, tab = page) => board(tab).getByLabel('스프린트 선택').selectOption({ label: name });
  const toggle = (tab = page) => board(tab).locator('.sprint-toggle').press('Enter');
  const click = (name, tab = page) => press(name, tab, board(tab));
  const create = async (name, start, end) => {
    await click('스프린트 만들기');
    await dialog().getByLabel('스프린트 이름').fill(name);
    await dialog().getByLabel('시작일').fill(start);
    await dialog().getByLabel('종료일').fill(end);
    await submit('저장');
  };
  const move = async (task, target, tab = page) => {
    await click(task + ' · 작업 이동', tab);
    await dialog(tab).getByLabel('이동할 스프린트').selectOption({ label: target });
    await submit('작업 이동', tab);
  };
  const snap = async (name, tab = page) => {
    await tab.locator('.db-sprints').last().evaluate(el => el.scrollIntoView({ block: 'center' }));
    await shot(tab, name);
  };
  const first = '출품작 선정', second = '도록 교정', third = '포스터 인쇄';
  const spring = '개막 준비', summer = '전시 홍보';
  await page.setViewportSize({ width: 1360, height: 980 });
  await mobile.setViewportSize({ width: 390, height: 844 });
  step('인라인 원본과 담당자·상태·일정 열');
  await page.goto(address);
  await saved();
  await add(host);
  await add(source);
  for (const [kind, name] of [['assignee', '담당자'], ['status', '진행 단계'], ['date', '완료 예정일']]) {
    await press('속성 추가', page, panel());
    await dialog().getByLabel('속성 유형').selectOption(kind);
    await dialog().getByLabel('속성 이름', { exact: true }).fill(name);
    if (kind === 'status') {
      for (const [index, option] of ['검토 전', '작업 중', '완료'].entries())
        await dialog().getByLabel('선택지 이름 ' + (index + 1)).fill(option);
    }
    await submit('저장');
  }
  for (const [i, name] of [first, second, third].entries()) {
    await press('행 추가', page, panel());
    await dialog().getByLabel('행 제목').fill(name);
    await submit('행 추가');
    await press(name + ' · 진행 단계 · 비어 있음', page, table());
    await dialog().getByRole('radio').nth(2 - i).check();
    await submit('저장');
    await press(name + ' · 완료 예정일 · 비어 있음', page, table());
    await dialog().getByLabel('완료 예정일', { exact: true }).fill('2028-03-0' + (i + 1));
    await submit('저장');
    if (i < 2) {
      await press(name + ' · 담당자 · 비어 있음', page, table());
      await press('나에게 지정', page, dialog());
      await submit('저장');
    }
  }
  step('스프린트 생성과 시작, 배정·진행률과 미배정');
  await toggle();
  await create(spring, '2028-02-29', '2028-03-07');
  await create(summer, '2028-03-08', '2028-03-15');
  await choose('예정 · ' + spring);
  await click('일정 편집');
  await dialog().getByLabel('종료일').fill('2028-03-06');
  await submit('저장');
  await click('스프린트 시작');
  await submit('스프린트 시작');
  await choose('미배정');
  await move(first, spring);
  await move(second, spring);
  await expect(board().getByRole('link')).toHaveCount(1);
  await choose('진행 중 · ' + spring);
  await expect(board()).toContainText('완료 1/2 · 50%');
  await expect(board()).toContainText('2028-03-06');
  await expect(board().getByLabel('내 작업만').locator('..')).toHaveCSS('white-space', 'nowrap');
  await snap('sprint');
  step('현재 문서에서 내 작업 검색과 상세 열기');
  await page.goto(address);
  await saved();
  await press('내 작업');
  await expect(dialog().getByRole('link')).toHaveCount(2);
  await shot(page, 'mine');
  await dialog().getByLabel('표 또는 작업 검색').fill('교정');
  await dialog().getByRole('link').press('Enter');
  await expect(page.locator('.doc-page-title')).toHaveText(second);
  const url = await open(source);
  await toggle();
  await mobile.goto(url);
  await saved(mobile);
  await toggle(mobile);
  await board(mobile).getByLabel('내 작업만').check();
  await expect(board(mobile).getByRole('link')).toHaveCount(0);
  await press('전체 표', mobile, panel(mobile));
  await press(third + ' · 담당자 · 비어 있음', mobile, table(mobile));
  await press('나에게 지정', mobile, dialog(mobile));
  await submit('저장', mobile);
  await expect(board(mobile).getByRole('link')).toHaveText(third);
  await board(mobile).getByLabel('내 작업만').uncheck();
  step('연결한 표의 작업 이동, 동시 편집과 재전송');
  await open(host);
  await press('원본 연결');
  const picker = dialog().getByLabel('연결할 원본');
  await picker.selectOption(await picker.locator('option').filter({ hasText: source }).getAttribute('value'));
  await submit('원본 연결');
  await toggle();
  await click(second + ' · 작업 이동', mobile);
  const attempts = [];
  await page.route('**/blocks', async route => {
    attempts.push(route.request().postDataJSON().changeId);
    if (attempts.length === 1) {
      expect((await route.fetch()).ok()).toBe(true);
      await route.abort('failed');
    } else await route.continue();
  });
  await move(third, summer);
  await page.unroute('**/blocks');
  expect(attempts).toHaveLength(2);
  expect(new Set(attempts).size).toBe(1);
  await expect(dialog(mobile).getByRole('alert')).toContainText('문서가 변경');
  await mobile.keyboard.press('Escape');
  await choose('예정 · ' + summer, mobile);
  await expect(board(mobile).getByRole('link')).toHaveText(third);
  await choose('진행 중 · ' + spring);
  await click('스프린트 종료');
  await expect(dialog()).toContainText('기존 배정은 유지');
  await shot(page, 'finish');
  await submit('스프린트 종료');
  await expect(board()).toContainText('완료 1/2 · 50%');
  await move(second, summer);
  await expect(board(mobile).getByRole('link')).toHaveCount(2);
  await choose('예정 · ' + summer);
  await click('스프린트 시작');
  await submit('스프린트 시작');
  await expect(board(mobile).locator('.sprint-toggle')).toContainText('진행 중');
  step('영문 다크 모드와 터치');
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
  await expect(mobile.locator('.db-sprints')).toContainText('Done 0/2');
  await mobile.getByLabel('My tasks only').tap();
  await expect(mobile.locator('.db-sprints')).toContainText('Done 0/1');
  expect(await mobile.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await snap('mobile', mobile);
  await mobile.getByRole('button', { name: 'Account menu' }).click();
  await mobile.getByRole('button', { name: '한국어' }).click();
  await saved(mobile);
  await mobile.keyboard.press('Escape');
  await open(source);
  step('상태 열 회수 중 초안과 집계 가림, 행과 담당자 변경');
  await click(third + ' · 작업 이동', mobile);
  const hide = async name => {
    await press('열 권한');
    await dialog().getByLabel('대상 열').selectOption({ label: name });
    await dialog().getByLabel('열 접근 범위').selectOption('hidden');
    await submit('열 권한 저장');
  };
  await whileCheckingAccess(mobile, () => hide('진행 단계'), async () => {
    await expect(dialog(mobile)).toHaveCount(0);
    await expect(mobile.locator('.db-sprints')).toHaveCount(0);
  });
  await toggle(mobile);
  await expect(board(mobile).getByRole('progressbar')).toHaveCount(0);
  await expect(board(mobile)).not.toContainText('작업 중');
  await press('페이지 트리', mobile);
  await press('내 작업', mobile);
  await expect(dialog(mobile).getByRole('link')).toHaveText(new RegExp(third));
  await hide('담당자');
  await expect(dialog(mobile)).toHaveCount(0);
  await press('내 작업', mobile);
  await expect(dialog(mobile).getByRole('link')).toHaveCount(0);
  await mobile.keyboard.press('Escape');
  await mobile.keyboard.press('Escape');
  await press('행 권한');
  await dialog().getByLabel('대상 행').selectOption({ label: '1 · ' + first });
  await dialog().getByLabel('행 접근 범위').selectOption('hidden');
  await submit('행 권한 저장');
  await expect(table(mobile).getByRole('link')).toHaveCount(2);
  await toggle(mobile);
  await expect(board(mobile)).toContainText('표시한 작업 2');
  await expect(board(mobile)).not.toContainText(first);
  await expect(board(mobile).getByRole('button', { name: '스프린트 만들기' })).toHaveCount(0);
}
