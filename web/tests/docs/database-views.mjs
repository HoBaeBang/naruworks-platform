import { expect } from '@playwright/test';

export async function checkPendingAccess(mobile, save, forbidden, ...drafts) {
  return whileCheckingAccess(mobile, save, async () => {
    const db = mobile.locator('.db-panel');
    await expect(db.getByText('표 접근 권한을 확인하고 있습니다.').first()).toBeVisible();
    await expect(mobile.locator('body')).not.toContainText(forbidden);
    for (const draft of drafts) await expect(mobile.locator('input[value="' + draft + '"]')).toHaveCount(0);
    await expect(db.locator('table, .db-views')).toHaveCount(0);
    await expect(mobile.getByLabel('표시할 원본')).toHaveCount(0);
  });
}

export async function whileCheckingAccess(mobile, save, verify) {
  // 권한 확인과 일반 동기화가 같은 순번을 각각 조회할 수 있어 둘 다 보류한다.
  const changes = url => url.searchParams.has('afterSeq') && url.pathname.includes('/docs/documents/');
  const held = [];
  let pause = true;
  await mobile.route(changes, route => {
    if (pause) held.push(route);
    else return route.continue();
  });
  try {
    await save();
    await expect.poll(() => held.length).toBeGreaterThan(0);
    await verify();
  } finally {
    pause = false;
    await Promise.all(held.map(route => route.continue()));
    await mobile.unroute(changes);
  }
}

export async function expandDatabaseTools(panel) {
  const more = panel.getByRole('button', { name: /^(데이터베이스 도구 더보기|More database tools)$/ });
  await expect(more).toBeVisible();
  if (await more.getAttribute('aria-expanded') === 'false') await more.press('Enter');
  await expect(more).toHaveAttribute('aria-expanded', 'true');
}

export function viewControls(page) {
  const source = '전시 준비';
  const host = '업무 목록';
  const saved = (tab = page) => expect(tab.locator('output')).toHaveText('저장됨');
  // 탐색 창 위에 열린 작업·알림 대화상자만 조작한다.
  const dialog = (tab = page) => tab.getByRole('dialog').and(tab.locator(':not(.tree-overlay)'));
  const panel = (tab = page) => tab.locator('.db-panel').filter({ has: views(tab) });
  const views = (tab = page) => tab.getByRole('group', { name: source + ' 표 보기' });
  const table = (tab = page) => panel(tab).getByRole('table');
  const links = (tab = page) => table(tab).getByRole('link');
  const press = async (name, tab = page, scope = tab) => {
    const button = scope.getByRole('button', { name, exact: true });
    await saved(tab);
    if (tab.viewportSize().width < 840 && ['자동화', '행 템플릿'].includes(name))
      await expandDatabaseTools(scope);
    await expect(button).toBeEnabled();
    await button.press('Enter');
  };
  const submit = async (name, tab = page) => {
    await press(name, tab, dialog(tab));
    await expect(dialog(tab)).toHaveCount(0);
    await saved(tab);
  };
  const field = (name, tab = page) => views(tab).getByLabel(name, { exact: true });
  const search = (tab = page) => field('표 검색', tab);
  const select = (name, tab = page) => field('보기 선택', tab).selectOption({ label: name });
  const settings = async (tab = page) => {
    const toggle = views(tab).getByRole('button', { name: tab.viewportSize().width < 840 ? /^필터( \(\d+\))?$/ : /^보기 설정/ });
    await saved(tab);
    await expect(toggle).toBeEnabled();
    if (await toggle.getAttribute('aria-expanded') === 'false') await toggle.press('Enter');
  };
  const add = async title => {
    await press('데이터베이스 만들기');
    await dialog().getByLabel('데이터베이스 이름').fill(title);
    await dialog().getByRole('radio', { name: /인라인/ }).press('Space');
    await submit('데이터베이스 만들기');
  };
  const open = async title => {
    await page.locator('.doc-tree').getByRole('link', { name: title, exact: true }).press('Enter');
    await expect(page.locator('.doc-page-title')).toHaveText(title);
    await saved();
    return page.url();
  };
  const shot = async (tab, name) => {
    if (process.env.DOCS_PAGE_SHOTS)
      await tab.screenshot({ path: process.env.DOCS_PAGE_SHOTS + '/' + name + '.png' });
  };
  const edit = async (name, value, tab = page) => {
    await press(name, tab);
    await dialog(tab).getByLabel('구역').fill(value);
    await submit('저장', tab);
  };
  const saveAs = async (name, shared) => {
    await settings();
    await press('새 보기 저장', page, views());
    await dialog().getByLabel('보기 이름').fill(name);
    if (shared) await dialog().getByLabel('공유 범위').selectOption('shared');
    await submit('보기 저장');
    await expect(field('보기 선택').locator('option:checked')).toContainText(name);
  };
  return { source, host, saved, dialog, panel, views, table, links, press, submit, field, search, select, settings, add, open, shot, edit, saveAs };
}

export async function databaseViews(page, mobile, address, step) {
  const { source, host, saved, dialog, panel, views, links, press, submit, field, search, select, settings, add, open, shot, edit, saveAs } = viewControls(page);
  await page.setViewportSize({ width: 1360, height: 980 });
  await mobile.setViewportSize({ width: 390, height: 830 });
  step('인라인 표에 행과 검색할 속성 추가');
  await page.goto(address);
  await saved();
  await add(host);
  await add(source);
  await press('속성 추가', page, panel());
  await dialog().getByLabel('속성 유형').selectOption('text');
  await dialog().getByLabel('속성 이름', { exact: true }).fill('구역');
  await submit('저장');
  for (const name of ['연주', '공연', '강연']) {
    await press('행 추가', page, panel());
    await dialog().getByLabel('행 제목').fill(name);
    await submit('행 추가');
    await edit(name + ' · 구역 · 비어 있음', name === '공연' ? '야외' : '실내');
  }
  step('개인 검색 저장과 원본 재열기');
  const second = await page.context().newPage();
  await second.goto(address);
  await saved(second);
  await search().fill('야외');
  await expect(links()).toHaveText(['공연']);
  await saveAs('개인 준비', false);
  await expect(views(second)).toContainText('개인 준비');
  await select('개인 · 개인 준비', second);
  await expect(search(second)).toHaveValue('야외');
  await expect(links(second)).toHaveText(['공연']);
  await second.close();
  const url = await open(source);
  await page.reload();
  await saved();
  await expect(search()).toHaveValue('야외');
  await mobile.goto(url);
  await saved(mobile);
  await expect(views(mobile)).not.toContainText('개인 준비');
  await expect(links(mobile)).toHaveCount(3);
  step('제목과 속성 복합 필터, 다중 정렬, 공용 저장');
  await select('기본 표');
  await settings();
  await press('필터 추가');
  await field('필터 1 값').fill('강연');
  await press('필터 추가');
  await field('필터 2 속성').selectOption({ label: '구역' });
  await field('필터 2 값').fill('야외');
  await expect(links()).toHaveCount(0);
  await field('필터 결합').selectOption('or');
  await press('정렬 추가');
  await field('정렬 1 속성').selectOption({ label: '구역' });
  await press('정렬 추가');
  await field('정렬 2 기준').selectOption('desc');
  await expect(links()).toHaveText(['강연', '공연']);
  await views().evaluate(el => el.scrollIntoView({ block: 'start' }));
  await shot(page, 'filters');
  await search().fill('공연');
  await saveAs('무대 배치', true);
  await expect(search()).toHaveValue('');
  await expect(links()).toHaveText(['강연', '공연']);
  await expect(views(mobile)).toContainText('무대 배치');
  await select('공용 · 무대 배치', mobile);
  await expect(links(mobile)).toHaveText(['강연', '공연']);
  await settings(mobile);
  expect(await mobile.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await views(mobile).evaluate(el => el.scrollIntoView({ block: 'start' }));
  await shot(mobile, 'mobile');
  step('모바일에서 행 수정으로 필터 대상 이탈과 상세 이동');
  await edit('공연 · 구역 · 야외', '실내', mobile);
  await expect(links(mobile)).toHaveText(['강연']);
  await expect(links()).toHaveText(['강연']);
  await links(mobile).press('Enter');
  await expect(mobile.locator('.doc-page-title')).toHaveText('강연');
  await mobile.goto(url);
  await saved(mobile);
  await expect(links(mobile)).toHaveText(['강연']);
  step('연결 표에서 이름 변경과 실시간 전파');
  await open(host);
  await press('원본 연결');
  const picker = dialog().getByLabel('연결할 원본');
  await picker.selectOption(await picker.locator('option').filter({ hasText: source }).getAttribute('value'));
  await submit('원본 연결');
  await expect(links()).toHaveText(['강연']);
  await settings();
  await press('보기 편집');
  await dialog().getByLabel('보기 이름').fill('강연 배치');
  await submit('보기 저장');
  await expect(views(mobile)).toContainText('강연 배치');
  await shot(page, 'linked');
  step('열 권한 회수 시 저장된 공용 조건과 모바일 초안 정리');
  await open(source);
  await settings(mobile);
  await field('필터 2 값', mobile).fill('화면 초안');
  await press('열 권한');
  await dialog().getByLabel('대상 열').selectOption({ label: '구역' });
  await dialog().getByLabel('열 접근 범위').selectOption('hidden');
  await checkPendingAccess(mobile, () => submit('열 권한 저장'), /강연 배치|구역|실내|야외/, '화면 초안');
  await expect(panel(mobile).getByText(/^열 권한이 적용되어 있습니다/)).toBeVisible();
  await expect(panel(mobile)).not.toContainText(/강연 배치|구역|실내|야외/);
  await expect(field('필터 2 값', mobile)).toHaveCount(0);
  await expect(field('보기 선택', mobile).locator('option:checked')).toHaveText('기본 표');
  await expect(links(mobile)).toHaveText(['연주', '공연', '강연']);
  const noResults = async (term, total) => {
    await search(mobile).fill(term);
    await expect(search(mobile)).toHaveValue(term);
    await expect(search(mobile)).toBeFocused();
    await expect(views(mobile)).toContainText('0 / ' + total);
    await expect(panel(mobile).getByText('조건에 맞는 행이 없습니다.')).toBeVisible();
    await expect(links(mobile)).toHaveCount(0);
  };
  await noResults('실내', 3);
  await press('검색·필터·정렬 초기화', mobile);
  await expect(search(mobile)).toHaveValue('');
  await expect(links(mobile)).toHaveText(['연주', '공연', '강연']);
  step('행 숨김과 제목 검색 제외, 공용 보기 삭제 후 기본 표 보존');
  await press('행 권한');
  await dialog().getByLabel('대상 행').selectOption({ label: '3 · 강연' });
  await dialog().getByLabel('행 접근 범위').selectOption('hidden');
  await submit('행 권한 저장');
  await expect(panel(mobile).getByText(/^행 권한이 적용되어 있습니다/)).toBeVisible();
  await expect(links(mobile)).toHaveText(['연주', '공연']);
  await noResults('강연', 2);
  await settings();
  await press('보기 삭제');
  await submit('삭제 확인');
  await expect(links()).toHaveCount(3);
  await expect(views()).not.toContainText('강연 배치');
  await select('개인 · 개인 준비');
  await expect(search()).toHaveValue('야외');
  await press('검색·필터·정렬 초기화');
  await expect(links()).toHaveCount(3);
}
