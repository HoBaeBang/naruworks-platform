import { expect } from '@playwright/test';

export async function treeTransition(page, guest, url, input, step, switchSession) {
  const root = url + '/docs/' + input.treeTransition;
  const api = url + '/api/v1/docs/documents/' + input.treeTransition;
  const snapshot = await (await page.request.get(api)).json();
  const find = title => snapshot.pages.find(item => item.title === title);
  const blocks = find('블록 활용');
  const database = find('나의 첫 프로젝트');
  const row = find('참석자 초대');
  const destination = item => root + (item ? '/pages/' + item.id : '');
  const tree = page.locator('.doc-tree');
  const link = (item, tab = page) => tab.locator('.doc-tree a[href="' + new URL(destination(item)).pathname + '"]');
  const saved = () => expect(page.locator('output')).toHaveText('저장됨');
  const arrived = async item => {
    await expect(page).toHaveURL(destination(item));
    await saved();
    await expect(page.locator('.doc-path a[aria-current]')).toHaveText(item?.title ?? snapshot.title);
    await expect(link(item)).toHaveAttribute('aria-current', 'page');
  };
  async function hold(tab, item) {
    let release;
    await tab.route(api + '?pageId=' + item.id, async route => {
      const response = await route.fetch();
      expect(response.ok()).toBe(true);
      release = () => route.fulfill({ response });
    }, { times: 1 });
    await link(item, tab).click();
    await expect.poll(() => Boolean(release)).toBe(true);
    await expect(tab.locator('.doc-content[aria-busy=true] .doc-page-loading')).toBeVisible();
    await expect(tab.locator('.doc-body .ProseMirror, .db-panel')).toHaveCount(0);
    return release;
  }

  step('느린 본문 요청 중에도 공통 화면과 트리 노드, 스크롤, 접힌 가지와 초점 유지');
  await page.setViewportSize({ width: 1440, height: 430 });
  await page.goto(root);
  await arrived();
  const reloads = [];
  page.on('request', request => { if (request.resourceType() === 'document') reloads.push(request.url()); });
  const selectors = ['header', 'footer', '.doc-workspace', '.doc-layout', '.doc-paper', '.doc-tools', '.doc-share', '.tree-dock', '.doc-tree', '.doc-my-tasks', '.page-filter input'];
  const shell = await page.evaluateHandle(names => names.map(name => document.querySelector(name)), selectors);
  const unchanged = async () => {
    expect(reloads).toEqual([]);
    expect(await page.evaluate(({ names, nodes }) => nodes.every((node, i) =>
      node?.isConnected && node === document.querySelector(names[i])), { nodes: shell, names: selectors })).toBe(true);
  };
  const fold = tree.getByRole('button', { name: database.title + ' 접기' });
  await fold.click();
  const expand = tree.getByRole('button', { name: database.title + ' 펼치기' });
  await link(blocks).focus();
  const offset = await tree.evaluate(nav => {
    nav.scrollTop = nav.scrollHeight;
    return nav.scrollTop;
  });
  expect(offset).toBeGreaterThan(0);
  const release = await hold(page, blocks);
  await unchanged();
  await expect(link(blocks)).toBeFocused();
  await expect(expand).toHaveAttribute('aria-expanded', 'false');
  expect(await tree.evaluate(nav => nav.scrollTop)).toBe(offset);
  await release();
  await arrived(blocks);
  await expect(page.locator('.doc-body')).toContainText('메모 정리하기');
  await unchanged();
  expect(await tree.evaluate(nav => nav.scrollTop)).toBe(offset);
  await expect(expand).toHaveAttribute('aria-expanded', 'false');

  step('상단 도구가 두 줄인 창에서도 페이지 전환 중 도구 높이와 공유 위치 보존');
  await page.setViewportSize({ width: 1340, height: 680 });
  const geometry = () => page.evaluate(() => {
    const tools = document.querySelector('.doc-tools').getBoundingClientRect();
    const share = document.querySelector('.doc-share').getBoundingClientRect();
    return [tools.x, tools.width, tools.height, share.x, share.y - tools.y];
  });
  const before = await geometry();
  expect(before[4]).toBeGreaterThan(30);
  const next = find('데이터베이스 활용');
  const unblock = await hold(page, next);
  await expect(page.locator('.doc-extra button')).toHaveCount(0);
  await expect(page.locator('.doc-share')).toBeDisabled();
  expect(await geometry()).toEqual(before);
  await unblock();
  await arrived(next);
  await expect(page.locator('.doc-share')).toBeEnabled();
  expect(await geometry()).toEqual(before);
  await link(blocks).click();
  await arrived(blocks);

  step('미저장 본문이 있으면 뒤로 이동 보류');
  const body = page.locator('.ProseMirror').first();
  let pending;
  await page.route('**/changes', route => { pending = route; }, { times: 1 });
  await body.fill('자료 정리하기');
  await expect.poll(() => Boolean(pending)).toBe(true);
  await page.evaluate(() => history.back());
  await expect(page.getByRole('alert')).toContainText('저장한 뒤');
  await expect(page).toHaveURL(destination(blocks));
  await expect(body).toHaveText('자료 정리하기');
  await pending.continue();
  await saved();

  step('DB와 행 이동, 속성 초안 보호와 기록 복귀');
  await expand.click();
  await link(database).press('Enter');
  await arrived(database);
  const table = page.getByRole('table', { name: '데이터베이스' });
  await table.getByRole('button', { name: '참석자 초대 · 예상 시간 · 2' }).click();
  const dialog = page.getByRole('dialog');
  await dialog.getByLabel('예상 시간').fill('5');
  await page.evaluate(() => history.back());
  await expect(page.locator('.doc-content [role=alert]')).toContainText('저장한 뒤');
  await expect(page).toHaveURL(destination(database));
  await expect(dialog.getByLabel('예상 시간')).toHaveValue('5');
  await page.keyboard.press('Escape');
  await table.getByRole('link', { name: row.title, exact: true }).click();
  await arrived(row);
  await expect(page.locator('.doc-body')).toContainText('초대할 팀원');
  await page.goBack();
  await arrived(database);
  await page.goForward();
  await arrived(row);
  await unchanged();

  step('뒤늦은 첫 응답 폐기와 제목·검색 조건 유지');
  const late = await hold(page, blocks);
  await link().click();
  await arrived();
  await late();
  const title = page.getByLabel('문서 제목');
  await title.fill('작성 중');
  await page.evaluate(() => history.back());
  await expect(page.getByRole('alert')).toContainText('저장한 뒤');
  await expect(page).toHaveURL(root);
  await expect(title).toHaveValue('작성 중');
  await title.fill(snapshot.title);
  await tree.getByRole('searchbox').fill('활용');
  await tree.getByRole('combobox').selectOption('page');
  const result = await link(blocks).elementHandle();
  await link(blocks).press('Enter');
  await arrived(blocks);
  await expect(tree.getByRole('searchbox')).toHaveValue('활용');
  await expect(tree.getByRole('combobox')).toHaveValue('page');
  expect(await result.evaluate(node => node.isConnected)).toBe(true);
  await expect(link(blocks)).toBeFocused();
  await unchanged();

  step('직접 접은 트리와 모바일 검색 조건 보존, 이동 후 서랍 닫기');
  const toggle = page.locator('.doc-path > button[aria-expanded]');
  await toggle.click();
  await page.goBack();
  await saved();
  await expect(page).toHaveURL(root);
  await expect(toggle).toHaveAttribute('aria-expanded', 'false');
  await page.setViewportSize({ width: 390, height: 844 });
  await toggle.click();
  await expect(tree.getByRole('searchbox')).toHaveValue('활용');
  const mobile = await hold(page, blocks);
  await expect(page.locator('.tree-overlay')).not.toBeVisible();
  const top = await page.locator('.doc-layout').evaluate(layout =>
    ['.doc-path > button[aria-expanded]', '.doc-tools > a', '.doc-share', '.doc-more'].map(selector =>
      layout.querySelector(selector).getBoundingClientRect().top));
  expect(new Set(top).size).toBe(1);
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(390);
  await mobile();
  await saved();
  await expect(page).toHaveURL(destination(blocks));
  await expect(page.locator('.tree-overlay')).not.toBeVisible();
  await expect(toggle).toBeFocused();
  await page.setViewportSize({ width: 1440, height: 900 });
  await expect(toggle).toHaveAttribute('aria-expanded', 'false');
  await toggle.click();
  await unchanged();
  await tree.getByRole('button', { name: '초기화' }).click();

  step('본문 검색 결과에서 행을 열어도 검색 모드와 입력, 현재 링크 유지');
  await tree.getByRole('button', { name: '본문', exact: true }).click();
  await tree.getByRole('searchbox').fill('초대할 팀원');
  await link(row).press('Enter');
  await arrived(row);
  await expect(tree.getByRole('searchbox')).toHaveValue('초대할 팀원');
  await page.goBack();
  await expect(page).toHaveURL(destination(blocks));
  await saved();
  await expect(tree.getByRole('searchbox')).toHaveValue('초대할 팀원');
  await tree.getByRole('button', { name: '제목', exact: true }).click();
  expect(reloads).toEqual([]);

  step('하위 주소 직접 진입 후 본문 응답 대기 중 공유 회수와 세션 교체');
  await guest.goto(destination(blocks));
  await expect(guest.locator('output')).toHaveText('Read only');
  const revoked = await hold(guest, row);
  const session = await page.request.get(url + '/api/v1/auth/session');
  const response = await page.request.delete(url + '/api/v1/drive/files/' + input.driveOutline + '/shares/' + input.member, {
    headers: { 'x-csrf-token': session.headers()['x-csrf-token'] },
  });
  expect(response.status()).toBe(204);
  await expect(guest.locator('output')).toHaveText('Disconnected', { timeout: 12000 });
  await revoked();
  await expect(guest.locator('.doc-tree, .doc-body .ProseMirror')).toHaveCount(0);
  const swapped = await hold(page, row);
  await switchSession();
  await swapped();
  await expect(page.locator('output')).toHaveText('연결 종료');
  await expect(page.locator('.doc-tree, .doc-body .ProseMirror')).toHaveCount(0);
}
