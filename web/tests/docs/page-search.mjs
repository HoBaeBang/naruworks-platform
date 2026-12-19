import { expect } from '@playwright/test';

const button = (page, name) => page.getByRole('button', { name, exact: true });
const hits = page => page.locator('.document-search .page-matches a');
const search = page => page.locator('.document-search input');
const text = '초대할 팀원';
const endpoint = '**/api/v1/docs/search';

export async function ownerSearch(owner, url, doc, row, edit, step, shot) {
  step('본문과 제목 검색 범위, 결과 종류, 전체 문서와 역링크');
  const page = await owner.context().newPage();
  await page.setViewportSize({ width: 1440, height: 950 });
  await page.goto(url + '/docs');
  const target = page.locator('.docs-recents a').filter({ hasText: /^문서$/ });
  await expect(target).toBeVisible();
  const href = await target.getAttribute('href');
  await edit(row.id, {
    action: 'mention', start: 0, end: 0, kind: 'page', value: href.split('/').pop(), label: '문서',
  });
  await button(page, '문서 검색').click();
  await search(page).fill(text);
  await expect(hits(page)).toContainText(row.title);
  await page.getByLabel('검색 범위', { exact: true }).selectOption('title');
  await expect(page.locator('.document-search')).toContainText('검색 결과 없음');
  await page.getByLabel('검색 범위', { exact: true }).selectOption('body');
  await page.getByLabel('결과 종류').selectOption('database');
  await expect(page.locator('.document-search')).toContainText('검색 결과 없음');
  await page.getByLabel('결과 종류').selectOption('row');
  await expect(hits(page)).toHaveAttribute('href', '/docs/' + doc + '/pages/' + row.id);
  if (process.env.DOCS_PAGE_SHOTS)
    await page.locator('.docs-home').screenshot({ path: process.env.DOCS_PAGE_SHOTS + '/home-search.png' });
  await page.goto(url + href);
  await expect(page.locator('output')).toHaveText('저장됨');
  await button(page.locator('.doc-tree'), '역링크').click();
  await expect(hits(page)).toContainText(row.title);
  await shot(page, 'backlinks');
  await hits(page).click();
  await expect(page).toHaveURL(url + '/docs/' + doc + '/pages/' + row.id);
  await expect(page.locator('.doc-body')).toContainText(text);
  await page.close();
}

export async function guestSearch(guest, url, row, step, shot) {
  step('보기 회원 본문 검색, 이전 요청 폐기와 다른 회원 응답 차단');
  const tree = guest.locator('.doc-tree');
  await button(tree, 'Body').click();
  const capture = guest.waitForResponse(endpoint);
  await search(guest).fill(text);
  const response = await (await capture).json();
  await expect(hits(guest)).toContainText(row.title);
  await search(guest).fill('');
  let delayed;
  await guest.route(endpoint, route => {
    delayed = () => route.fulfill({ json: response });
  }, { times: 1 });
  await search(guest).fill(text);
  await expect.poll(() => !!delayed).toBe(true);
  await search(guest).fill('없는 본문');
  await expect(tree).toContainText('No matches');
  await delayed();
  await expect(hits(guest)).toHaveCount(0);
  await guest.route(endpoint, route => route.fulfill({
    json: { ...response, sessionId: crypto.randomUUID() },
  }), { times: 1 });
  await search(guest).fill(text);
  await expect(tree).toContainText('Check your sign-in status');
  await expect(hits(guest)).toHaveCount(0);
  await expect(tree.locator('.document-search')).toHaveCount(0);
  await button(tree, 'Titles').click();
  await button(tree, 'Body').click();
  await expect(search(guest)).toHaveValue('');
  await expect(tree.getByLabel('Result type')).toHaveValue('');
  await tree.getByLabel('Result type').selectOption('row');
  await search(guest).fill(text);
  await expect(hits(guest)).toContainText(row.title);
  await shot(guest, 'body-mobile');
  await button(tree, 'Titles').click();

  step('다른 탭의 최근 문서·즐겨찾기와 전체 문서 검색');
  const home = await guest.context().newPage();
  await home.goto(url + '/docs');
  const recent = home.locator('.docs-recents');
  await expect(recent.getByRole('link')).toHaveCount(1);
  await recent.getByRole('button').click();
  await button(home, 'Favorites').click();
  await expect(recent.getByRole('link')).toHaveCount(1);
  step('전체 문서 본문 검색과 행 종류 필터');
  await button(home, 'Search documents').click();
  await search(home).fill(text);
  await expect(hits(home)).toContainText(row.title);
  // 행을 숨기기 전에 허용된 응답을 붙잡아 둔다. 회수 후 화면에 잠깐이라도 되살아나면 실패한다.
  step('숨기기 직전의 행 응답 보류');
  let release;
  await home.route(endpoint, route => {
    release = () => route.fulfill({ json: response });
  }, { times: 1 });
  await home.locator('.document-search').getByLabel('Result type').selectOption('row');
  await expect.poll(() => !!release).toBe(true);
  await home.evaluate(() => {
    window.staleResult = false;
    new MutationObserver(() => {
      if (document.querySelector('.document-search .page-matches a')) window.staleResult = true;
    }).observe(document.body, { childList: true, subtree: true });
  });
  return {
    async hidden() {
      await release();
      await expect(home.locator('.document-search')).toContainText('No matches', { timeout: 12000 });
      await expect(hits(home)).toHaveCount(0);
      expect(await home.evaluate(() => window.staleResult)).toBe(false);
      await button(home, 'Favorites').click();
      await expect(recent.getByRole('link')).toHaveCount(1);
    },
    async revoked() {
      step('회수 뒤 열린 즐겨찾기 자동 갱신');
      await home.bringToFront();
      await expect(recent).toContainText('Star a recent document', { timeout: 15000 });
      await button(home, 'Recent documents').click();
      await expect(recent.getByRole('link')).toHaveCount(0);
      step('홈 회원이 바뀐 응답 차단');
      let firstVisit = false;
      await home.route('**/api/v1/docs/home', route => route.fulfill({ json: {
        sessionId: crypto.randomUUID(), firstVisit,
        documents: [{ id: crypto.randomUUID(), title: '다른 회원의 문서', favorite: true }],
      } }));
      for (firstVisit of [false, true]) {
        await home.reload();
        await expect(home.locator('.docs-home')).toContainText('Check your sign-in status');
        await expect(home.locator('.docs-home button, .docs-recents, .docs-welcome, .document-search')).toHaveCount(0);
        await expect(home.locator('body')).not.toContainText('다른 회원의 문서');
      }
      await home.close();
    },
  };
}
