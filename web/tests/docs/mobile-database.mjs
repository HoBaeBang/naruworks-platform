import { expect } from '@playwright/test';
import { foldTable, foldPage } from './fold-table.mjs';
import { detailPanel } from './detail-panel.mjs';

const button = (scope, name) => scope.getByRole('button', { name, exact: true });
const saved = page => expect(page.locator('output')).toHaveText('저장됨');
const align = panel => panel.evaluate(el => el.scrollIntoView({ block: 'start' }));

export async function mobileDatabase(page, step, shot) {
  const panel = page.locator('.db-panel');
  const table = panel.getByRole('table');
  const headers = table.getByRole('columnheader');
  const rows = table.getByRole('link');
  const find = panel.getByRole('searchbox', { name: '표 검색' });
  const settings = panel.getByRole('button', { name: /^필터( \(\d+\))?$/ });
  const more = button(panel, '데이터베이스 도구 더보기');
  const add = button(panel, '행 추가');
  const full = button(panel, '전체 표');
  const summary = button(panel, '행 요약');
  const dialog = page.getByRole('dialog');
  const size = (width, height) => page.setViewportSize({ width, height });
  const guide = page.url();
  const writes = [];
  const record = request => {
    if (request.url().endsWith('/blocks')) writes.push(request.postDataJSON().operation.action);
  };
  page.on('request', record);
  await detailPanel(page, panel, step, shot);
  step('인라인 표의 행 요약·검색·필터와 모바일 터치 영역');
  const count = await rows.count();
  expect(count).toBeGreaterThan(1);
  for (const [width, height] of [[320, 640], [360, 840], [738, 819], [390, 844], [816, 616], [416, 657]]) {
    await size(width, height);
    await expect(headers).toHaveText(['제목', '상태']);
    await expect(rows).toHaveCount(count);
    await expect(button(panel, '자동화')).toHaveCount(0);
    await expect(settings).toContainText('필터');
    await rows.last().scrollIntoViewIfNeeded();
    await align(panel);
    const nav = page.getByRole('navigation', { name: '문서 탐색' });
    await expect.poll(async () => {
      const last = await rows.last().boundingBox();
      return last.y + last.height <= (await nav.boundingBox()).y;
    }).toBe(true);
    if ([320, 360, 816].includes(width)) await shot('db-' + width);
    for (const target of [more, add, full, settings, panel.locator('.db-search'), rows.first()]) {
      const box = await target.boundingBox();
      expect(box.width).toBeGreaterThanOrEqual(44);
      expect(box.height).toBeGreaterThanOrEqual(44);
    }
    expect(await panel.locator('.db-scroll').evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true);
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);
  }
  await find.fill('참석자');
  await expect(rows).toHaveText(['참석자 초대']);
  await settings.tap();
  await button(panel, '필터 추가').tap();
  const filter = panel.getByLabel('필터 1 값', { exact: true });
  await filter.fill('회의장');
  await expect(rows).toHaveCount(0);
  await filter.fill('초대');
  await expect(rows).toHaveCount(1);
  await settings.tap();
  await full.tap();
  await expect(button(table, '참석자 초대 · 예상 시간 · 2')).toBeVisible();
  const columns = await headers.allTextContents();
  expect(columns.length).toBeGreaterThan(2);
  step('명시한 전체 표·필터·검색어 유지, 데스크톱과 요약 왕복');
  await size(1280, 900);
  await expect(more).toHaveCount(0);
  await expect(headers).toHaveText(columns);
  await size(360, 840);
  await expect(headers).toHaveText(columns);
  await expect(find).toHaveValue('참석자');
  await settings.press('Enter');
  await expect(filter).toHaveValue('초대');
  await settings.press('Enter');
  await summary.press('Enter');
  await expect(headers).toHaveText(['제목', '상태']);
  await expect(rows).toHaveCount(1);
  await button(panel, '검색·필터·정렬 초기화').tap();
  await expect(rows).toHaveCount(count);
  step('데이터베이스 도구에서 회원 폼 열기와 Esc 초점 복귀');
  await more.press('Enter');
  for (const name of ['자동화', '행 템플릿', '회원 폼', '속성 추가']) await expect(button(panel, name)).toBeVisible();
  await align(panel);
  await shot('db-tools');
  await button(panel, '회원 폼').press('Enter');
  await expect(dialog).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(button(panel, '회원 폼')).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(more).toBeFocused();
  await expect(more).toHaveAttribute('aria-expanded', 'false');
  const shape = panel.getByLabel('보기 형식');
  await shape.selectOption('list');
  await expect(panel.getByRole('article')).toHaveCount(count);
  await size(816, 616);
  await expect(shape).toHaveValue('list');
  await shape.selectOption('table');
  await expect(headers).toHaveText(columns);
  await foldTable(page, panel, step, shot);
  expect(writes).toEqual([]);

  step('전체 페이지에서 기존 행 추가를 한 번만 실행하고 인라인에서 확인');
  await panel.locator('.db-heading a').tap();
  await expect(page.locator('.doc-page-title')).toBeVisible();
  await saved(page);
  await size(390, 844);
  await expect(add).toBeVisible();
  await expect(button(page, '행 추가')).toHaveCount(1);
  await expect(more).toHaveAttribute('aria-expanded', 'false');
  await expect(headers).toHaveText(['제목', '상태']);
  await page.evaluate(() => scrollTo(0, 0));
  await shot('db-page');
  const longTitle = '행사장 약도 보내기 · 서울 워크숍 오시는길_세부약도.pdf';
  await add.tap();
  await dialog.getByLabel('행 제목').fill(longTitle);
  await size(1280, 860);
  await expect(dialog.getByLabel('행 제목')).toHaveValue(longTitle);
  await size(416, 657);
  await button(dialog, '행 추가').press('Enter');
  await expect(dialog).toHaveCount(0);
  await saved(page);
  await expect(rows).toHaveCount(count + 1);
  await foldPage(page, panel, longTitle, step, shot);
  expect(writes).toEqual(['createRow']);
  page.off('request', record);
  await page.goto(guide);
  await saved(page);
  await expect(rows).toHaveCount(count + 1);
  await expect(table.getByRole('link', { name: longTitle })).toHaveCount(1);
}

export async function englishDatabase(page, shot) {
  const panel = page.locator('.db-panel');
  await align(panel);
  await expect(panel.getByRole('columnheader')).toHaveText(['Title', 'Status']);
  await expect(button(panel, 'Add row')).toBeVisible();
  await expect(button(panel, 'More database tools')).toBeVisible();
  await expect(button(panel, 'Full table')).toBeVisible();
  await shot('db-dark', page);
}
