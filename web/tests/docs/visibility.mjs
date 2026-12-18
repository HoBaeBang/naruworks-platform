import { expect } from '@playwright/test';

export async function visibility(browser, url, input, step) {
  async function signIn(cookie, path) {
    const context = await browser.newContext({ locale: 'ko-KR' });
    const [name, value] = cookie.split('=');
    await context.addCookies([{ name, value, url, httpOnly: true, sameSite: 'Lax' }]);
    const page = await context.newPage();
    page.setDefaultTimeout(10000);
    await page.goto(url + path);
    return page;
  }
  const link = (scope, name) => scope.getByRole('link', { name, exact: true });
  const docs = (scope) => link(scope, '나루닥스');
  const member = await signIn(input.owner, '/');
  const admin = await signIn(input.guest, '/admin/services');
  const toggle = admin.getByRole('switch', { name: '나루닥스' });
  async function setVisible(visible) {
    await toggle.click();
    const dialog = admin.getByRole('dialog');
    await dialog.getByRole('button', { name: visible ? '서비스 노출' : '서비스 숨기기' }).click();
    await expect(dialog).toHaveCount(0);
    await expect(toggle).toHaveAttribute('aria-checked', String(visible));
  }
  async function switcher(page, visible) {
    const response = page.waitForResponse((res) => res.url().endsWith('/catalog/services'));
    await page.getByRole('button', { name: '서비스 전환' }).click();
    expect((await response).status()).toBe(200);
    await expect(docs(page.locator('header'))).toHaveCount(visible ? 1 : 0);
    await page.keyboard.press('Escape');
  }
  step('회원 홈과 헤더, 드라이브에서 같은 문서 확인');
  await expect(toggle).toBeChecked();
  await expect(docs(member)).toHaveCount(1);
  await switcher(member, true);
  await docs(member).click();
  const title = '운영 일정';
  const text = '연말 운영 계획을 확인합니다.';
  await member.getByRole('textbox', { name: '문서 제목' }).fill(title);
  await member.getByRole('button', { name: '문서 만들기', exact: true }).click();
  const body = member.locator('.ProseMirror');
  await expect(member.locator('output')).toHaveText('저장됨');
  const address = member.url();
  const saved = member.waitForResponse((res) => res.url().endsWith('/changes'));
  await body.fill(text);
  expect((await saved).status()).toBe(200);
  await expect(member.locator('output')).toHaveText('저장됨');
  await link(member, '내 드라이브').click();
  await link(member, 'naru-docs').click();
  const sidebar = member.locator('.drive-sidebar');
  await expect(docs(sidebar)).toHaveCount(1);
  await expect(link(member, title)).toHaveAttribute('href', new URL(address).pathname);
  const expand = member.getByRole('button', { name: title + ' 하위 문서 펼치기' });
  await expand.press('Enter');
  await expect(member.locator('.drive-outline')).toContainText('열 수 있는 하위 문서가 없습니다');
  const create = await member.context().newPage();
  await create.goto(url + '/docs');
  await create.getByRole('textbox', { name: '문서 제목' }).fill('숨김 후 생성 불가');
  // 버전 알림을 놓친 생성 화면에서도 서버가 먼저 접근을 차단해야 한다.
  await create.route('**/catalog/revision', (route) => route.abort());
  const home = await signIn(input.watcher, '/');
  const tiles = home.locator('.tiles');
  const header = home.locator('header');
  const menu = home.getByRole('button', { name: '서비스 전환' });
  await expect(docs(tiles)).toHaveCount(1);
  await menu.click();
  await expect(docs(header)).toBeVisible();
  const retry = await signIn(input.owner, '/drive');
  await retry.getByText('새 폴더').click();
  const draft = retry.getByRole('textbox');
  await draft.fill('편집 중인 폴더');
  await retry.context().setOffline(true);

  step('숨김 직후 열린 홈·메뉴·드라이브 자동 갱신과 기존 문서 직접 진입 차단');
  await setVisible(false);
  step('숨김 전에 열어 둔 생성 화면에서 저장 거부');
  await expect(create.getByRole('textbox', { name: '문서 제목' })).toHaveValue('숨김 후 생성 불가');
  const [refused] = await Promise.all([
    create.waitForResponse((res) => res.url().endsWith('/docs/documents'), { timeout: 5000 }),
    create.getByRole('button', { name: '문서 만들기', exact: true }).click(),
  ]);
  expect(refused.status()).toBe(404);
  await create.unroute('**/catalog/revision');
  await expect(create.getByText('접근 권한이 없습니다.')).toBeVisible();
  step('숨김 후 열린 홈·메뉴와 사이드바의 자동 갱신');
  expect((await member.request.get(url + '/api/v1/docs/documents/' + address.split('/').pop())).status()).toBe(404);
  await expect(docs(tiles)).toHaveCount(0);
  await expect(docs(header)).toHaveCount(0);
  await expect(menu).toHaveAttribute('aria-expanded', 'true');
  await expect(docs(sidebar)).toHaveCount(0);
  await expect(member.locator('.drive-outline, .drive-expand')).toHaveCount(0);
  await expect(link(member, title)).toHaveAttribute('href', new URL(address).pathname);
  await expect(link(header, '나루 드라이브')).toBeVisible();

  step('통신 복구 후 한쪽 목록의 첫 응답 실패와 다음 주기 재시도 중 입력 보존');
  const failed = retry.waitForResponse(
    (res) => res.url().endsWith('/catalog/services?poll=true') && res.status() === 503,
  );
  await retry.route('**/catalog/services?poll=true', (route) => route.fulfill({ status: 503 }), {
    times: 1,
  });
  await retry.context().setOffline(false);
  await failed;
  await expect(draft).toHaveValue('편집 중인 폴더');
  await expect(retry.locator('.drive-sidebar a[href="/docs"]')).toHaveCount(0);
  await expect(draft).toHaveValue('편집 중인 폴더');

  step('숨긴 서비스의 직접 주소와 드라이브 파일 진입 차단');
  const direct = await member.context().newPage();
  await direct.goto(address);
  await expect(direct.getByText('접근 권한이 없습니다.')).toBeVisible();
  await expect(direct.locator('.ProseMirror')).toHaveCount(0);
  await link(member, title).click();
  await expect(member.getByText('접근 권한이 없습니다.')).toBeVisible();
  await expect(body).toHaveCount(0);
  await member.goBack();
  await expect(link(member, title)).toBeVisible();

  step('재노출 후 별도 조작 없이 홈과 메뉴, 드라이브 복구');
  await setVisible(true);
  await expect(docs(tiles)).toBeVisible();
  await expect(docs(header)).toBeVisible();
  await expect(docs(sidebar)).toBeVisible();
  await expect(expand).toHaveAttribute('aria-expanded', 'false');
  await expect(retry.locator('.drive-sidebar a[href="/docs"]')).toHaveCount(1);
  await expect(draft).toHaveValue('편집 중인 폴더');
  await expect(direct.locator('.ProseMirror')).toHaveCount(0);
  await direct.close();
  await retry.context().close();
  await switcher(member, true);
  await member.goto(url + '/drive');
  await link(member, 'naru-docs').click();
  await expect(link(member, '숨김 후 생성 불가')).toHaveCount(0);
  await link(member, title).click();
  await expect(member).toHaveURL(address);
  await expect(body).toHaveText(text);
  await expect(member.locator('output')).toHaveText('저장됨');

  const filter = await signIn(input.owner, '/');
  await filter.getByRole('button', { name: '서비스 전환' }).click();
  await categories(admin, filter, step);
  await filter.context().close();
  await expect(body).toHaveText(text);
  step('다른 회원의 세션으로 교체 시 기존 화면과 열린 메뉴 제거');
  const [name, value] = input.guest.split('=');
  await home.context().addCookies([{ name, value, url, httpOnly: true, sameSite: 'Lax' }]);
  await expect(home.getByText(/세션이 만료/)).toBeVisible();
  await expect(home.locator('.tiles, .popover')).toHaveCount(0);
  await home.context().close();
  await create.close();
  await suspension(admin, member, address, text, step);
}

async function categories(admin, member, step) {
  const click = (name) => admin.getByRole('button', { name, exact: true }).click();
  const dialog = admin.getByRole('dialog');
  const choice = admin.getByRole('combobox', { name: '나루닥스' });
  const title = '공동 작업';
  const remove = title + ' 카테고리 삭제';

  async function saveName(name) {
    await dialog.getByRole('textbox').fill(name);
    await click('저장');
    await expect(dialog).toHaveCount(0);
  }
  async function assign(value) {
    // 관리자 화면에서 저장이 끝나면 서비스 전환 메뉴를 열기 전에도 카탈로그가 갱신된다.
    const refreshed = admin.waitForResponse((res) => res.url().endsWith('/catalog/services'));
    await choice.selectOption(value);
    const { items } = await (await refreshed).json();
    expect(items.find((item) => item.slug === 'naru-docs').categoryId).toBe(value);
    await expect(choice).toBeEnabled();
    await expect(choice).toHaveValue(value);
  }
  async function checkHome(page, name, absent) {
    await page.getByRole('button', { name: '서비스 전환' }).click();
    const header = page.locator('header');
    await expect(header.getByRole('link', { name: absent, exact: true })).toHaveCount(0);
    await header.getByRole('link', { name, exact: true }).click();
    await expect(page.locator('.filter')).toContainText(name);
    await expect(page.locator('.tiles .service')).toHaveCount(1);
    await expect(page.locator('.tiles').getByRole('link', { name: '나루닥스' })).toBeVisible();
  }

  step('관리자 카테고리 추가·이름 변경과 나루닥스 배정');
  const tab = admin.getByRole('link', { name: '카테고리', exact: true });
  await tab.click();
  const original = await choice.inputValue();
  await click('카테고리 추가');
  await saveName('작업실');
  const added = await choice.getByRole('option', { name: '작업실' }).getAttribute('value');
  expect(added).toBeTruthy();
  await assign(added);
  const header = member.locator('header');
  const category = (name) => header.getByRole('link', { name, exact: true });
  await expect(category('작업실')).toBeVisible();
  await expect(category('문서')).toHaveCount(0);
  await category('작업실').click();
  await expect(member.locator('.filter')).toContainText('작업실');
  await member.getByRole('button', { name: '서비스 전환' }).click();
  await click('작업실 이름 변경');
  await saveName(title);
  await expect(category(title)).toBeVisible();
  await expect(category('작업실')).toHaveCount(0);
  await expect(member.locator('.filter')).toContainText(title);
  await expect(member.locator('.tiles .service')).toHaveCount(1);
  await expect(member.locator('.tiles').getByRole('link', { name: '나루닥스' })).toBeVisible();

  step('배정된 카테고리 삭제 차단 대화상자와 서버의 원본 유지');
  await click(remove);
  await expect(dialog).toContainText('배정된 서비스를 다른 카테고리로 옮긴 뒤 삭제해 주세요.');
  await expect(dialog.getByRole('button', { name: '카테고리 삭제' })).toHaveCount(0);
  await dialog.getByText('닫기', { exact: true }).click();
  await expect(choice).toHaveValue(added);
  await expect(admin.getByRole('button', { name: remove })).toBeVisible();

  step('관리자의 헤더와 홈 필터 비교');
  await checkHome(admin, title, '문서');


  step('기존 카테고리로 복귀 후 삭제하고 두 화면의 서비스 배정 확인');
  await Promise.all([
    admin.waitForResponse((res) => res.url().endsWith('/catalog/services')),
    admin.goto(new URL('/admin/categories', admin.url()).href),
  ]);
  await expect(choice).toHaveValue(added);
  await assign(original);
  await click(remove);
  const deleted = admin.waitForResponse(
    (res) => res.request().method() === 'DELETE' && res.url().endsWith('/categories/' + added),
  );
  await click('카테고리 삭제');
  expect((await deleted).status()).toBe(204);
  await expect(dialog).toHaveCount(0);
  await expect(choice.getByRole('option', { name: title })).toHaveCount(0);
  await checkHome(admin, '문서', title);
  await expect(category('문서')).toBeVisible();
  await expect(category(title)).toHaveCount(0);
  await expect(member.locator('.filter')).toHaveCount(0);
  await expect(member.locator('.tiles .service')).toHaveCount(2);
}

async function suspension(admin, member, address, text, step) {
  const api = new URL('/api/v1', address).href;
  const row = admin.getByRole('row').filter({ hasText: '일반 회원' });
  const suspend = row.getByRole('button', { name: '정지', exact: true });
  const dialog = admin.getByRole('dialog');
  step('정지 취소 후 회원 상태와 문서 유지');
  await admin.goto(new URL('/admin/members', address).href);
  await suspend.click();
  await expect(dialog).toContainText('최대 5분');
  await dialog.getByRole('button', { name: '취소' }).click();
  await admin.reload();
  await expect(row).toContainText('활동 중');
  await member.goto(address);
  await expect(member.locator('.ProseMirror')).toHaveText(text);

  step('회원 정지 확정 후 기존 세션의 직접 주소 진입 차단');
  await member.goto(new URL('/', address).href);
  await member.clock.install();
  await suspend.click();
  await dialog.getByRole('button', { name: '회원 정지' }).click();
  await expect(row).toContainText('정지됨');
  const document = api + '/docs/documents/' + new URL(address).pathname.split('/').pop();
  const denied = member.waitForResponse((res) => res.url() === document);
  await member.goto(address);
  expect((await denied).status()).toBe(404);
  await expect(member).toHaveURL(address);
  await expect(member.getByRole('alert')).toContainText('문서를 열 수 없습니다');
  await expect(member.locator('.ProseMirror')).toHaveCount(0);
  await expect(member.getByText(text)).toHaveCount(0);

  step('회원 화면의 4분 자동 갱신이 정지를 감지하고 세션을 폐기');
  const refresh = member.waitForResponse((res) => res.url() === api + '/auth/session/refresh');
  await member.clock.fastForward(245000);
  const response = await refresh;
  expect(response.status()).toBe(403);
  expect((await response.json()).code).toBe('MEMBER_SUSPENDED');
  await expect(member.getByRole('alert')).toContainText('정지된 계정');
  await expect(member.getByText(text)).toHaveCount(0);

  step('정지 해제 후 활동 상태 복구와 폐기한 세션의 재사용 거부');
  await row.getByRole('button', { name: '정지 해제' }).click();
  await expect(row).toContainText('활동 중');
  await admin.reload();
  await expect(row).toContainText('활동 중');
  expect((await member.request.get(api + '/auth/session')).status()).toBe(401);
}
