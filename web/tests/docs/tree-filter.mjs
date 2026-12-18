import { expect } from '@playwright/test';

export async function treeFilter(owner, guest, url, doc, file, member, step) {
  const address = url + '/docs/' + doc;
  const api = url + '/api/v1/docs/documents/' + doc;
  const session = await owner.request.get(url + '/api/v1/auth/session');
  const headers = { 'x-csrf-token': session.headers()['x-csrf-token'] };
  const snapshot = async (id) =>
    (await owner.request.get(api + (id ? '?pageId=' + id : ''))).json();
  const edit = async (pageId, operation) => {
    const data = await snapshot(pageId);
    const response = await owner.request.post(api + '/blocks', {
      headers,
      data: {
        pageId,
        blockId: data.blocks[0].blockId,
        changeId: crypto.randomUUID(),
        baseSeq: data.headSeq,
        operation,
      },
    });
    expect(response.status()).toBe(200);
  };
  const tree = (page) => page.locator('.doc-tree');
  const search = (page) => tree(page).getByRole('searchbox');
  const kind = (page) => tree(page).getByRole('combobox');
  const results = (page) => tree(page).locator('.page-matches a');
  const button = (page, name) => page.getByRole('button', { name, exact: true });
  const link = (page, id) => tree(page).locator('a[href$="' + id + '"]');
  const shot = async (page, name) => {
    expect(await tree(page).evaluate((node) => node.scrollWidth <= node.clientWidth)).toBe(true);
    if (process.env.DOCS_PAGE_SHOTS)
      await tree(page).screenshot({ path: process.env.DOCS_PAGE_SHOTS + '/' + name + '.png' });
  };
  const initial = await snapshot();
  const [a, b] = initial.pages.filter((p) => !p.parentId && !p.titlePropertyId);
  const db = initial.pages.find((p) => p.titlePropertyId);
  const row = initial.pages.find((p) => p.title === '참석자 초대');
  const pages = [crypto.randomUUID(), crypto.randomUUID()];
  step('동명 페이지 준비');
  for (const id of pages) await edit(a.id, { action: 'createPage', id, title: '겨울 전시 Plan' });
  const baseline = await snapshot();
  await owner.setViewportSize({ width: 1440, height: 950 });
  const marker = 'LocalQuery81267';
  const leaks = [];
  owner.on('websocket', (socket) => socket.on('framesent', ({ payload }) => {
    if (String(payload).includes(marker)) leaks.push('ws');
  }));
  await owner.goto(address);
  await expect(owner.locator('output')).toHaveText('저장됨');
  const toggle = button(owner, a.title + ' 접기');
  await toggle.press('Enter');
  await expect(link(owner, pages[0])).toHaveCount(0);

  step('공백과 빈 결과, 검색어 전송과 저장 금지');
  owner.on('request', (request) => {
    if ((request.url() + (request.postData() ?? '')).includes(marker)) leaks.push('http');
  });
  await search(owner).fill('  ');
  await expect(tree(owner).locator('.page-matches')).toHaveCount(0);
  await search(owner).fill(marker);
  await expect(tree(owner).getByRole('status')).toContainText('검색 결과 없음');
  await expect(results(owner)).toHaveCount(0);
  await search(owner).press('Escape');
  await expect(search(owner)).toHaveValue('');
  expect(
    await owner.evaluate(
      (query) =>
        JSON.stringify([location.href, history.state, localStorage, sessionStorage]).includes(
          query,
        ),
      marker,
    ),
  ).toBe(false);

  step('한글 조합과 접힌 동명 자식, 키보드 초기화');
  const ime = await owner.context().newCDPSession(owner);
  await ime.send('Input.imeSetComposition', { text: '겨울', selectionStart: 2, selectionEnd: 2 });
  await expect(search(owner)).toHaveValue('겨울');
  await ime.send('Input.insertText', { text: '겨울' });
  await expect(owner).toHaveURL(address);
  await expect(results(owner)).toHaveCount(2);
  await search(owner).fill(' 겨울 전시 PLAN ');
  await kind(owner).selectOption('page');
  for (const [i, id] of pages.entries()) {
    await expect(link(owner, id)).toContainText('겨울 전시 Plan (' + (i + 1) + ')');
    await expect(link(owner, id)).toContainText(a.title);
  }
  await shot(owner, 'desktop');
  await button(owner, '초기화').press('Enter');
  await expect(search(owner)).toBeFocused();
  await expect(kind(owner)).toHaveValue('');
  await expect(button(owner, a.title + ' 펼치기')).toHaveAttribute('aria-expanded', 'false');
  await expect(link(owner, pages[0])).toHaveCount(0);
  await kind(owner).selectOption('database');
  await expect(results(owner)).toHaveCount(1);
  await expect(results(owner)).toContainText(db.title);
  await kind(owner).selectOption('row');
  await expect(results(owner)).toHaveCount(initial.pages.filter((p) => p.rowId).length);
  await search(owner).fill('참석자');
  await search(owner).press('ArrowDown');
  await expect(link(owner, row.id)).toBeFocused();
  expect((await snapshot()).headSeq).toEqual(baseline.headSeq);
  expect(leaks).toEqual([]);
  await link(owner, row.id).press('Enter');
  await expect(owner).toHaveURL(address + '/pages/' + row.id);
  await expect(owner.locator('.doc-body')).toContainText('초대할 팀원');

  step('영어 모바일 다크와 읽기 전용 동명 경로');
  await guest.setViewportSize({ width: 390, height: 844 });
  await guest.goto(address);
  await expect(guest.locator('html')).toHaveAttribute('data-theme', 'dark');
  await button(guest, 'Page tree').tap();
  await search(guest).fill('Plan');
  await kind(guest).selectOption('page');
  await expect(results(guest)).toHaveCount(2);
  await edit(pages[1], { action: 'movePage', parentId: b.id, position: 0 });
  await expect(link(guest, pages[1])).toContainText(b.title, { timeout: 10000 });
  await expect(link(guest, pages[0])).toContainText(a.title);
  await expect(link(guest, pages[0])).not.toContainText('(1)');
  await tree(guest).evaluate((nav) => { nav.scrollTop = nav.scrollHeight; });
  await shot(guest, 'mobile');

  step('다른 기기에서 제목 변경과 보관');
  await edit(pages[1], { action: 'renamePage', title: '개장일' });
  await expect(results(guest)).toHaveCount(1, { timeout: 10000 });
  await expect(link(guest, pages[0])).toBeVisible();
  await edit(pages[0], { action: 'setPageState', id: pages[0], state: 'archived' });
  await expect(tree(guest).getByRole('status')).toContainText('No matches', { timeout: 10000 });
  await expect(tree(guest)).not.toContainText('겨울 전시 Plan');
  await button(guest, 'Reset').tap();
  await expect(link(guest, pages[1])).toContainText('개장일');

  step('다른 기기에서 행 숨김과 공유 회수');
  await kind(guest).selectOption('row');
  await search(guest).fill('참석자');
  await expect(link(guest, row.id)).toBeVisible();
  await edit(db.id, {
    action: 'database',
    sourceId: db.sourceId,
    change: { action: 'setRowAccess', memberId: member, rowId: row.rowId, mode: 'hidden' },
  });
  await expect(tree(guest).getByRole('status')).toContainText('No matches', { timeout: 10000 });
  await expect(link(guest, row.id)).toHaveCount(0);
  await search(guest).fill('');
  await expect(results(guest).first()).toBeVisible();
  await expect(tree(guest)).not.toContainText(row.title);
  expect(
    (
      await owner.request.delete(url + '/api/v1/drive/files/' + file + '/shares/' + member, {
        headers,
      })
    ).status(),
  ).toBe(204);
  await expect(tree(guest)).toHaveCount(0, { timeout: 15000 });
  expect(leaks).toEqual([]);
}
