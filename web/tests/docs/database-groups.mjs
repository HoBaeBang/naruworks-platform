import { expect } from '@playwright/test';
import { foldGroups } from './fold-table.mjs';
import { viewControls } from './database-views.mjs';

async function checkContrast(tab) {
  const mark = tab.locator('.db-color-mark').first();
  await expect(mark).toBeVisible();
  const minimum = await mark.evaluate(el => {
    const ctx = document.createElement('canvas').getContext('2d');
    const luminance = color => {
      ctx.fillStyle = color;
      ctx.fillRect(0, 0, 1, 1);
      const [r, g, b] = [...ctx.getImageData(0, 0, 1, 1).data].map(x => {
        const v = x / 255;
        return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
      });
      return .2126 * r + .7152 * g + .0722 * b;
    };
    const tr = el.closest('tr');
    const old = tr.dataset.tone;
    const ratios = ['red', 'green', 'blue', 'amber', 'purple'].map(tone => {
      tr.dataset.tone = tone;
      const text = luminance(getComputedStyle(el).color);
      const bg = luminance(getComputedStyle(el.closest('td')).backgroundColor);
      return (Math.max(text, bg) + .05) / (Math.min(text, bg) + .05);
    });
    tr.dataset.tone = old;
    return Math.min(...ratios);
  });
  expect(minimum).toBeGreaterThanOrEqual(4.5);
}

export async function databaseGroups(page, mobile, address, step) {
  const { source, host, saved, dialog, panel, views, table, links, press, submit, field, search,
    select, settings, add, open, shot, saveAs } = viewControls(page);
  const groups = (tab = page) => table(tab).locator('.db-group');
  const total = (tab = page) => table(tab).locator('.db-total');
  const mark = (name, tab = page) => table(tab).locator('tr').filter({ hasText: name }).locator('.db-color-mark');
  const create = async (kind, name) => {
    await press('속성 추가', page, panel());
    await dialog().getByLabel('속성 유형').selectOption(kind);
    await dialog().getByLabel('속성 이름', { exact: true }).fill(name);
    if (kind === 'status') {
      for (const [i, label] of ['접수', '진행 중', '마감'].entries())
        await dialog().getByLabel('선택지 이름 ' + (i + 1)).fill(label);
    }
    await submit('저장');
  };
  const status = async (name, choice, tab = page) => {
    const cell = table(tab).getByRole('button', { name: name + ' · 단계 ·' });
    await saved(tab);
    await expect(cell).toBeEnabled();
    await cell.press('Enter');
    await dialog(tab).getByRole('radio', { name: new RegExp(choice) }).press('Space');
    await submit('저장', tab);
  };
  await page.setViewportSize({ width: 1360, height: 1000 });
  await mobile.setViewportSize({ width: 390, height: 830 });
  step('인라인 표의 그룹과 숫자 집계');
  await page.goto(address);
  await saved();
  await add(host);
  await add(source);
  await create('status', '단계');
  await create('number', '예약');
  for (const [name, choice, n] of [['연주', '접수', '12'], ['공연', '접수', '28'], ['강연', '진행 중', '60']]) {
    await press('행 추가', page, panel());
    await dialog().getByLabel('행 제목').fill(name);
    await submit('행 추가');
    await status(name, choice);
    await press(name + ' · 예약 · 비어 있음');
    await dialog().getByLabel('예약').fill(n);
    await submit('저장');
  }
  await settings();
  await field('그룹 기준').selectOption({ label: '단계' });
  await press('집계 추가', page, views());
  await press('집계 추가', page, views());
  await field('집계 2 방식').selectOption('average');
  await expect(groups()).toHaveCount(3);
  await expect(groups().nth(0)).toContainText('예약 합계 40');
  await expect(groups().nth(0)).toContainText('예약 평균 20');
  await expect(groups().nth(2)).toContainText('0행');
  await expect(total()).toContainText('예약 합계 100');
  await search().fill('없음');
  await expect(links()).toHaveCount(0);
  await expect(total()).toContainText('전체 · 0행');
  await expect(total()).toContainText('합계 —');
  await search().fill('');
  step('겹치는 색 조건 우선순위와 명도 대비');
  for (const [i, color] of ['blue', 'green'].entries()) {
    await press('색 규칙 추가', page, views());
    const title = '색 규칙 ' + (i + 1);
    await field(title + ' 속성').selectOption({ label: '예약' });
    await field(title + ' 기준').selectOption('gt');
    await field(title + ' 값').fill(i ? '20' : '10');
    await field(title + ' 색상').selectOption(color);
  }
  await expect(mark('공연')).toHaveText('규칙 1 · 파랑');
  await press('색 규칙 2 위로', page, views());
  await expect(mark('공연')).toHaveText('규칙 1 · 초록');
  await expect(mark('연주')).toHaveText('규칙 2 · 파랑');
  await checkContrast(page);
  await views().evaluate(el => el.scrollIntoView({ block: 'start' }));
  await shot(page, 'settings');
  step('개인과 공용 저장, 원본 재열기와 두 기기 상태 변경');
  await saveAs('내 예약', false);
  await saveAs('공유 예약', true);
  const url = await open(source);
  await page.reload();
  await saved();
  await expect(total()).toContainText('예약 합계 100');
  await mobile.goto(url);
  await saved(mobile);
  await expect(views(mobile)).not.toContainText('내 예약');
  await select('공용 · 공유 예약', mobile);
  await expect(views(mobile).getByRole('button', { name: '행 요약', exact: true })).toBeVisible();
  await expect(mark('공연', mobile)).toHaveText('규칙 1 · 초록');
  await foldGroups(mobile, panel(mobile), step);
  await status('공연', '진행 중', mobile);
  await expect(groups().nth(0)).toContainText('예약 합계 12');
  await expect(groups().nth(1)).toContainText('예약 합계 88');
  await expect(total(mobile)).toContainText('예약 합계 100');
  await expect(links(mobile)).toHaveText(['연주', '공연', '강연']);
  await views().evaluate(el => el.scrollIntoView({ block: 'center' }));
  await shot(page, 'groups');
  step('연결한 표에서 그룹 해제와 공용 설정 동기화');
  await open(host);
  await press('원본 연결');
  const picker = dialog().getByLabel('연결할 원본');
  await picker.selectOption(await picker.locator('option').filter({ hasText: source }).getAttribute('value'));
  await submit('원본 연결');
  await expect(groups().nth(1)).toContainText('예약 평균 44');
  await settings();
  await field('그룹 기준').selectOption('');
  await press('보기 편집');
  await submit('보기 저장');
  await expect(groups(mobile)).toHaveCount(0);
  await expect(total(mobile)).toContainText('예약 합계 100');
  await settings();
  await field('그룹 기준').selectOption({ label: '단계' });
  await press('보기 편집');
  await submit('보기 저장');
  await expect(groups(mobile)).toHaveCount(3);
  step('모바일 영어 다크 모드, 가로 넘침과 색 대비 확인');
  await press('회원 메뉴', mobile);
  await press('어둡게', mobile);
  await expect(mobile.locator('html')).toHaveAttribute('data-theme', 'dark');
  await press('EN', mobile);
  await expect(mobile.locator('output')).toHaveText('Saved');
  await mobile.reload();
  await expect(mobile.locator('output')).toHaveText('Saved');
  await expect(mobile.locator('.db-total')).toContainText('예약 Sum 100');
  await expect(mobile.locator('.db-color-mark').first()).toHaveText('Rule 2 · Blue');
  await expect(mobile.locator('html')).toHaveAttribute('data-theme', 'dark');
  await checkContrast(mobile);
  await mobile.locator('.db-views').evaluate(el => el.scrollIntoView({ block: 'start' }));
  expect(await mobile.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await mobile.locator('.db-scroll').evaluate(el => { el.scrollLeft = el.scrollWidth; });
  await expect.poll(() => mobile.locator('.db-scroll').evaluate(el => el.scrollLeft)).toBeGreaterThan(0);
  await shot(mobile, 'dark');
  step('숨긴 열과 행은 집계·규칙과 표시 개수에서 제외');
  await open(source);
  const db = mobile.locator('.db-panel');
  await press('행 권한');
  await dialog().getByLabel('대상 행').selectOption({ label: '3 · 강연' });
  await dialog().getByLabel('행 접근 범위').selectOption('hidden');
  await submit('행 권한 저장');
  await expect(db).not.toContainText('강연');
  await expect(db.locator('table a')).toHaveCount(2);
  expect(await db.locator('.db-scroll').evaluate(el => el.scrollLeft)).toBe(0);
  await expect(db.locator('.db-view-tools').first()).toContainText('2 / 2');
  await expect(db.locator('.db-total, .db-color-mark, .db-group')).toHaveCount(0);
  const english = async name => {
    const target = db.getByRole('button', { name, exact: true });
    await expect(mobile.locator('output')).toHaveText('Saved');
    await expect(target).toBeEnabled();
    await target.press('Enter');
  };
  await english('Filters');
  await db.getByLabel('Group by', { exact: true }).selectOption({ label: '단계' });
  await english('Add calculation');
  await expect(db.locator('.db-total')).toContainText('예약 Sum 40');
  await expect(db.locator('.db-group').nth(1)).toContainText('예약 Sum 28');
  await english('Full table');
  await db.locator('.db-scroll').evaluate(el => { el.scrollLeft = el.scrollWidth; });
  expect(await db.locator('.db-scroll').evaluate(el => el.scrollLeft)).toBeGreaterThan(0);
  await press('열 권한');
  await dialog().getByLabel('대상 열').selectOption({ label: '예약' });
  await dialog().getByLabel('열 접근 범위').selectOption('hidden');
  await submit('열 권한 저장');
  await expect(db.getByText(/^Column permissions apply/)).toBeVisible();
  await expect(db.locator('table a')).toHaveCount(2);
  await expect(db).not.toContainText(/예약|Sum|Rule|Average/);
  expect(await db.locator('.db-scroll').evaluate(el => el.scrollLeft)).toBe(0);
  await expect(db.locator('.db-total, .db-color-mark, .db-group')).toHaveCount(0);
}
