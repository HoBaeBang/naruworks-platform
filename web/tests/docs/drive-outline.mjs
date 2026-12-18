import { expect } from '@playwright/test';

export async function driveOutline(owner, guest, url, file, member, step, switchDevice) {
  const button = (page, name) => page.getByRole('button', { name, exact: true });
  const link = (page, name) => page.getByRole('link', { name, exact: true });
  const title = '나루닥스 시작하기';
  const project = '나의 첫 프로젝트';
  const row = '참석자 초대';
  const drive = url + '/drive';
  const open = (page, name) =>
    button(page, page === owner ? name + ' 하위 문서 펼치기' : 'Expand subpages of ' + name);
  const shot = async (page, name) => {
    if (process.env.DOCS_PAGE_SHOTS)
      await page.screenshot({ path: process.env.DOCS_PAGE_SHOTS + '/' + name + '.png' });
  };
  const waitForList = async (page) => {
    let delayed;
    await page.route(
      '**/outline',
      async (route) => {
        const response = await route.fetch();
        delayed = () => route.fulfill({ response });
      },
      { times: 1 },
    );
    await open(page, title).press('Enter');
    await expect.poll(() => Boolean(delayed)).toBe(true);
    return delayed;
  };

  step('기본 접힘, 빈 문서와 폴더 이동');
  const fetched = [];
  owner.on('request', (request) => {
    const path = new URL(request.url()).pathname;
    if (path.startsWith('/api/v1/docs/documents/')) fetched.push(path.split('/').pop());
  });
  await owner.setViewportSize({ width: 1440, height: 950 });
  await owner.goto(drive);
  await expect(open(owner, '문서')).toHaveAttribute('aria-expanded', 'false');
  expect(fetched).toEqual([]);
  await open(owner, '문서').press('Space');
  await expect(owner.locator('.drive-outline')).toContainText('열 수 있는 하위 문서가 없습니다');
  await link(owner, 'naru-docs').click();
  await expect(owner.locator('.drive-outline')).toHaveCount(0);
  await expect(link(owner, title)).toBeVisible();
  const folder = owner.url();
  const release = await waitForList(owner);
  await expect(owner.locator('.drive-outline')).toContainText('불러오는 중');
  await link(owner.locator('.drive-path'), '내 드라이브').click();
  await release();
  await expect(owner.locator('.drive-outline')).toHaveCount(0);

  step('오류 재시도, 선택 유지와 키보드로 행 열기');
  await owner.goto(folder);
  await button(owner, title + ' 상세 정보').click();
  await owner.route('**/outline', (route) => route.abort(), { times: 1 });
  await open(owner, title).press('Enter');
  await button(owner, '다시 시도').press('Enter');
  await expect(open(owner, project)).toHaveAttribute('aria-expanded', 'false');
  await expect(owner.getByText(row, { exact: true })).toHaveCount(0);
  await open(owner, project).press('Space');
  const target = link(owner, row + ' 행');
  await expect(target).toBeVisible();
  await expect(owner.locator('.drive-detail h2')).toHaveText(title);
  await expect(owner.locator('tr[data-active=true]')).toHaveCount(1);
  await expect(owner.locator('.drive-pages li > div > a')).toHaveCount(9);
  expect(fetched.every((part) => part === 'outline')).toBe(true);
  await shot(owner, 'desktop');
  await button(owner, project + ' 하위 문서 접기').press('Enter');
  await expect(target).toHaveCount(0);
  await open(owner, project).press('Enter');
  const dest = await target.getAttribute('href');
  await target.press('Enter');
  await expect(owner).toHaveURL(url + dest);
  await expect(owner.locator('.doc-body')).toContainText('초대할 팀원');

  step('다운로드 금지 문서 제외, 영어 모바일 다크와 공유 문서 읽기');
  await guest.setViewportSize({ width: 390, height: 844 });
  const shared = drive + '?tab=shared';
  await guest.goto(shared);
  await expect(guest.locator('html')).toHaveAttribute('data-theme', 'dark');
  await expect(open(guest, title)).toBeVisible();
  await expect(guest.locator('.drive-expand')).toHaveCount(1);
  await open(guest, title).click();
  await open(guest, project).click();
  const mobileRow = link(guest, row + ' Row');
  await expect(mobileRow).toBeVisible();
  expect(await guest.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  const caption = guest.locator('.drive-doc-name .item-name span');
  expect(
    await caption.evaluate((node) => node.clientWidth > 80 && node.scrollWidth <= node.clientWidth),
  ).toBe(true);
  await shot(guest, 'mobile');
  await guest.setViewportSize({ width: 1100, height: 850 });
  await expect(guest.locator('.drive-outline td')).toHaveAttribute('colspan', '6');
  await guest.setViewportSize({ width: 390, height: 844 });
  await expect(guest.locator('.drive-outline td')).toHaveAttribute('colspan', '2');
  await mobileRow.press('Enter');
  await expect(guest).toHaveURL(url + dest);
  await expect(guest.locator('.doc-body')).toContainText('초대할 팀원');

  step('다른 탭에서 같은 문서의 가지를 펼침');
  const watch = await guest.context().newPage();
  await watch.goto(shared);
  await open(watch, title).click();
  await expect(open(watch, project)).toBeVisible();
  await open(watch, project).click();
  const watchRow = link(watch, row + ' Row');
  await expect(watchRow).toBeVisible();
  const api = url + '/api/v1/docs/documents/' + dest.split('/')[2];
  const db = (await link(watch, project + ' Database').getAttribute('href')).split('/').pop();
  const rowId = dest.split('/').pop();
  const session = await owner.request.get(url + '/api/v1/auth/session');
  const edit = async (pageId, operation) => {
    const data = await (await owner.request.get(api + '?pageId=' + pageId)).json();
    const page = (id) => data.pages.find((item) => item.id === id);
    const response = await owner.request.post(api + '/blocks', {
      headers: { 'x-csrf-token': session.headers()['x-csrf-token'] },
      data: {
        pageId,
        blockId: data.blocks[0].blockId,
        changeId: crypto.randomUUID(),
        baseSeq: data.headSeq,
        operation: operation(page),
      },
    });
    expect(response.status()).toBe(200);
  };
  step('다른 기기가 제목을 바꾸거나 행을 숨기면 표시 중인 가지에 반영');
  await edit(rowId, () => ({ action: 'renamePage', title: '초대장 발송' }));
  const renamed = link(watch, '초대장 발송 Row');
  await expect(renamed).toBeVisible({ timeout: 10000 });
  await expect(watchRow).toHaveCount(0);
  await watch.evaluate(() => window.dispatchEvent(new Event('focus')));
  await expect(renamed).toBeVisible();
  await edit(db, (page) => ({
    action: 'database',
    sourceId: page(db).sourceId,
    change: { action: 'setRowAccess', memberId: member, rowId: page(rowId).rowId, mode: 'hidden' },
  }));
  await expect(renamed).toHaveCount(0, { timeout: 10000 });
  await expect(link(watch, '장소 예약 Row')).toBeVisible();
  await guest.goto(shared);
  step('다른 기기에서 공유를 회수하면 이전 응답을 노출하지 않음');
  const delayed = await waitForList(guest);
  const response = await owner.request.delete(
    url + '/api/v1/drive/files/' + file + '/shares/' + member,
    {
      headers: { 'x-csrf-token': session.headers()['x-csrf-token'] },
    },
  );
  expect(response.status()).toBe(204);
  await delayed();
  await expect(guest.locator('.drive-outline')).toContainText('unavailable');
  await expect(guest.locator('.drive-pages')).toHaveCount(0);
  await expect(watch.locator('.drive-outline')).toContainText('unavailable', { timeout: 10000 });
  await expect(watch.locator('.drive-pages')).toHaveCount(0);
  await guest.reload();
  await expect(button(guest, '문서')).toBeVisible();
  await expect(guest.locator('.drive-expand')).toHaveCount(0);
  step('목록을 받기 전에 같은 회원의 다른 세션으로 바뀌어도 제목을 표시하지 않음');
  await owner.goto(folder);
  const stale = await waitForList(owner);
  await switchDevice();
  await stale();
  await expect(owner.getByText('세션이 만료되었습니다. 다시 로그인해 주세요.')).toBeVisible();
  await expect(owner.locator('.drive-pages')).toHaveCount(0);
}
