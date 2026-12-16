import { expect } from '@playwright/test';
import { viewControls } from './database-views.mjs';

export async function publicForms(page, mobile, address, step) {
  const { source, add, dialog, panel, links, press, submit, saved, shot } = viewControls(page);
  const button = (name, tab = page) => tab.getByRole('button', { name, exact: true });
  const configure = () => press('회원 폼', page, panel());
  const guest = dialog().locator('.guest-link');
  const feedback = guest.getByRole('status');
  const copy = async () => {
    await button('비회원 주소 복사').click();
    await expect(feedback).toContainText('복사했습니다');
    return page.evaluate(() => navigator.clipboard.readText());
  };
  await page.setViewportSize({ width: 1360, height: 1000 });
  await page.context().grantPermissions(['clipboard-read', 'clipboard-write']);
  step('회원 폼 게시와 비회원 접수 기본 차단');
  await page.goto(address);
  await saved();
  await add(source);
  for (const [kind, name] of [
    ['text', '내부 메모'],
    ['number', '수량'],
    ['createdBy', '작성자'],
  ]) {
    await press('속성 추가', page, panel());
    await dialog().getByLabel('속성 유형').selectOption(kind);
    await dialog().getByLabel('속성 이름', { exact: true }).fill(name);
    await submit('저장');
  }
  await configure();
  await dialog().getByLabel('폼 제목').fill('전시 도록 신청');
  await dialog().getByLabel('안내 문구').fill('행사 당일 안내 데스크에서 받아 가세요.');
  await dialog().getByLabel('제목 질문 문구').fill('예약자 이름');
  await dialog().getByLabel('질문 추가').selectOption({ label: '수량' });
  await dialog().getByLabel('필수').nth(1).check();
  await expect(guest).toHaveCount(0);
  await button('회원에게 게시').click();
  await expect(guest).toContainText('비회원 응답 · 차단');
  await button('비회원 응답 허용').click();
  await expect(button('비회원 주소 복사')).toHaveCount(0);
  await shot(page, 'allow');
  await button('비회원 주소 발급').click();
  await expect(feedback).toContainText('발급했습니다');
  await shot(page, 'manage');
  const url = await copy();
  expect(url.startsWith(new URL('/forms#', address).href)).toBe(true);
  await page.keyboard.press('Escape');
  await configure();
  expect((await copy()) === url).toBe(true);
  await page.keyboard.press('Escape');

  step('비회원 모바일 한영 전환과 원본·회원 세션 분리');
  const token = new URL(url).hash.slice(1);
  let leak = false;
  mobile.on('request', (request) => {
    const { pathname } = new URL(request.url());
    const headers = request.headers();
    if (request.url().includes(token) || headers.referer?.includes(token)) leak = true;
    if (
      pathname.startsWith('/api/v1/') &&
      (pathname !== '/api/v1/public/forms' || headers.cookie || headers['x-form-link'] !== token)
    )
      leak = true;
  });
  await mobile.goto(url);
  const form = mobile.locator('.member-form');
  await expect(form).toContainText('비회원 응답');
  await expect(mobile.locator('body')).not.toContainText(/내부 메모|작성자|전시 준비/);
  await expect(mobile.locator('footer')).toBeVisible();
  await expect(mobile.locator('header a[href="/login"]')).toHaveCount(4);
  expect(await mobile.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(
    true,
  );
  await shot(mobile, 'mobile');
  await button('EN', mobile).click();
  await expect(form).toContainText('Guest response');
  await form.getByLabel('예약자 이름').fill('방문객');
  await form.getByLabel('수량').fill('2');
  await shot(mobile, 'english');
  await button('Submit response', mobile).click();
  await expect(form).toContainText('Response submitted');
  expect(leak).toBe(false);
  await expect(links()).toHaveText(['방문객']);
  await expect(panel()).toContainText('비회원');
  await shot(page, 'rows');

  step('재발급 시 기존 주소 폐기와 열린 화면 차단');
  await mobile.reload();
  await expect(form).toContainText('Guest response');
  await configure();
  await button('주소 재발급').click();
  await button('비회원 주소 발급').click();
  const next = await copy();
  expect(url === next).toBe(false);
  await expect(mobile.getByText('This form is unavailable.')).toBeVisible({ timeout: 11000 });
  await expect(mobile.locator('body')).not.toContainText('전시 도록 신청');
  await mobile.goto(next);
  await expect(form).toContainText('Guest response');
  step('제출 도중 회수 후 재검사');
  await form.getByLabel('예약자 이름').fill('제출 대기');
  await form.getByLabel('수량').fill('1');
  let held;
  await mobile.route('**/api/v1/public/forms', (route) => {
    if (route.request().method() === 'POST') held = route;
    else return route.continue();
  });
  await button('Submit response', mobile).click();
  await expect.poll(() => Boolean(held)).toBe(true);
  await button('주소 회수').click();
  await expect(feedback).toContainText('회수했습니다');
  await held.continue();
  await expect(mobile.getByText('This form is unavailable.')).toBeVisible();
  await shot(mobile, 'revoked');
  await page.keyboard.press('Escape');
  await page.reload();
  await saved();
  await expect(links()).toHaveText(['방문객']);
}
