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
  const create = await member.context().newPage();
  await create.goto(url + '/docs');
  await create.getByRole('textbox', { name: '문서 제목' }).fill('숨김 후 생성 불가');
  const home = await member.context().newPage();
  await home.goto(url + '/');
  await expect(docs(home)).toHaveCount(1);

  step('관리자 숨김 직후 열린 홈에서 기존 타일로 진입 거부');
  await setVisible(false);
  // 이미 그린 타일은 다음 조회까지 남을 수 있다. 클릭해도 새 문서 화면은 열리지 않아야 한다.
  if (await docs(home).count()) {
    const updated = home.waitForResponse((res) => res.url().endsWith('/catalog/services'));
    await docs(home).click();
    expect((await updated).status()).toBe(200);
  } else await home.goto(url + '/docs');
  await expect(home.getByText('접근 권한이 없습니다.')).toBeVisible();
  await expect(home.getByRole('textbox', { name: '문서 제목' })).toHaveCount(0);

  step('숨김 전에 열어 둔 생성 화면에서 저장 거부');
  const refused = create.waitForResponse((res) => res.url().endsWith('/docs/documents'));
  await create.getByRole('button', { name: '문서 만들기', exact: true }).click();
  expect((await refused).status()).toBe(404);
  await expect(create.getByText('접근 권한이 없습니다.')).toBeVisible();

  step('서비스 메뉴 재조회와 새 홈, 직접 주소 및 기존 파일 진입 차단');
  await switcher(member, false);
  await expect(docs(sidebar)).toHaveCount(0);
  await home.locator('header .brand').click();
  await expect(link(home, '나루 드라이브')).toBeVisible();
  await expect(docs(home)).toHaveCount(0);
  await home.goto(address);
  await expect(home.getByText('접근 권한이 없습니다.')).toBeVisible();
  await expect(home.locator('.ProseMirror')).toHaveCount(0);
  await member.reload();
  await expect(link(member, title)).toHaveAttribute('href', new URL(address).pathname);
  await expect(docs(sidebar)).toHaveCount(0);
  await link(member, title).click();
  await expect(member.getByText('접근 권한이 없습니다.')).toBeVisible();
  await expect(body).toHaveCount(0);

  step('재노출 후 홈과 서비스 메뉴, 드라이브에서 원래 문서 복구');
  await setVisible(true);
  await switcher(home, true);
  await home.goto(url + '/');
  await expect(docs(home)).toHaveCount(1);
  await member.goto(url + '/drive');
  await expect(docs(sidebar)).toHaveCount(1);
  await link(member, 'naru-docs').click();
  await expect(link(member, '숨김 후 생성 불가')).toHaveCount(0);
  await link(member, title).click();
  await expect(member).toHaveURL(address);
  await expect(body).toHaveText(text);
  await expect(member.locator('output')).toHaveText('저장됨');
}
