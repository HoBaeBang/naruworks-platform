import { expect } from '@playwright/test';
import { viewControls } from './database-views.mjs';

export async function wiki(page, mobile, address, step, file, member) {
  const { press, dialog, saved, submit, shot } = viewControls(page);
  const panel = (tab = page) => tab.locator('.wiki');
  const link = (name, tab = page) => panel(tab).getByRole('link', { name, exact: true });
  const body = tab => tab.locator('.doc-body .ProseMirror').first();
  const assign = async index => {
    await press('담당자 지정');
    await dialog().getByLabel('페이지 담당자').selectOption({ index });
    await submit('담당자 지정');
  };
  const verify = async tab => {
    await press('페이지 검증', tab);
    await dialog(tab).getByLabel('만료일 (KST)').fill('2099-04-15');
    await submit('페이지 검증', tab);
    await expect(panel(tab)).toContainText('검증 완료');
  };
  await page.setViewportSize({ width: 1360, height: 960 });
  await mobile.setViewportSize({ width: 390, height: 844 });
  await page.goto(address);
  await mobile.goto(address);
  await saved(mobile);
  step('일반 문서, 키보드 취소와 초점 복귀');
  await expect(panel()).toHaveCount(0);
  await expect(mobile.getByText('위키로 전환')).toHaveCount(0);
  for (const title of ['관람객 안내', '작품 설치와 철수', '전시장 점검표']) {
    await press('하위 페이지 만들기');
    await dialog().getByLabel('페이지 제목').fill(title);
    await submit('하위 페이지 만들기');
    await expect(page.locator('.doc-tree')).toContainText(title);
  }
  await press('위키로 전환');
  await page.keyboard.press('Escape');
  await expect(page.getByRole('button', { name: '위키로 전환' })).toBeFocused();
  await press('위키로 전환');
  await submit('위키로 전환');
  await expect(panel(mobile)).toContainText('위키 홈');
  await expect(body(page)).toContainText('전시 일정');
  await press('내 담당 페이지 0', mobile);
  await expect(panel(mobile)).toContainText('내가 담당하는 페이지가 없습니다.');
  step('첫 페이지 검증과 하위 페이지 배정');
  await assign(1);
  await verify(page);
  await link('관람객 안내').press('Enter');
  await expect(page.locator('.doc-page-title')).toHaveText('관람객 안내');
  await assign(2);
  await expect(panel(mobile)).toContainText('관람객 안내');
  await link('관람객 안내', mobile).tap();
  await saved(mobile);
  await expect(panel(mobile).getByText('담당자 지정')).toHaveCount(0);
  await verify(mobile);
  await expect(panel()).toContainText('검증 완료');
  await mobile.reload();
  await expect(panel(mobile)).toContainText('2099-04-15');
  await press('검증 취소', mobile);
  await submit('검증 취소', mobile);
  await expect(panel()).toContainText('미검증');
  await verify(mobile);
  await expect(panel()).toContainText('검증 완료');
  await body(page).fill('전시 해설은 매일 오후 두 시에 시작합니다.');
  await expect(panel(mobile)).toContainText('미검증');
  await verify(mobile);
  await link('위키 홈').press('Enter');
  await saved();
  await expect(panel().getByText(/검증 완료/)).toHaveCount(2);
  await shot(page, 'home');
  step('열린 화면의 만료 재조회와 영문 모바일 다크 모드');
  // 한국 자정까지 기다리는 대신 첫 조회의 남은 시간과 다음 응답의 만료 상태만 바꾼다.
  const pattern = '**/api/v1/docs/documents/*?pageId=*';
  let reads = 0;
  await mobile.route(pattern, async route => {
    const response = await route.fetch();
    const data = await response.json();
    const entry = data.wiki.assignments.find(a => a.mine);
    entry.remainingMs = ++reads === 1 ? 900 : null;
    await route.fulfill({ response, json: data });
  });
  await mobile.reload();
  await expect(panel(mobile)).toContainText('검증 완료');
  await expect(panel(mobile)).toContainText('만료됨');
  expect(reads).toBeGreaterThan(1);
  await mobile.unroute(pattern);
  await press('회원 메뉴', mobile);
  const profile = '**/api/v1/account/profile';
  const dark = mobile.waitForResponse(profile);
  await press('어둡게', mobile);
  expect((await dark).ok()).toBe(true);
  await expect(mobile.locator('html')).toHaveAttribute('data-theme', 'dark');
  const english = mobile.waitForResponse(profile);
  await press('EN', mobile);
  expect((await english).ok()).toBe(true);
  await expect(mobile.locator('output')).toHaveText('Saved');
  await mobile.keyboard.press('Escape');
  await link('Wiki home', mobile).tap();
  await panel(mobile).getByRole('button', { name: 'Assigned to me 1' }).tap();
  await expect(panel(mobile)).toContainText('Verified through');
  await expect(link('작품 설치와 철수', mobile)).toHaveCount(0);
  expect(await mobile.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await shot(mobile, 'mobile');
  step('담당자의 편집권 회수 후 열린 화면과 재부여');
  const api = new URL('/api/v1/', address).href;
  const session = await page.request.get(api + 'auth/session');
  for (const role of ['view', 'edit']) {
    const result = await page.request.put(api + 'drive/files/' + file + '/shares/' + member, {
      headers: { 'x-csrf-token': session.headers()['x-csrf-token'] },
      data: { role, downloadAllowed: true },
    });
    expect(result.ok()).toBe(true);
    await expect(panel()).not.toContainText('이서연', { timeout: 22000 });
    await mobile.reload();
    await expect(panel(mobile)).toContainText('Assigned to me 0');
  }
  step('해제 전 안내, 다른 기기 갱신, 재전환 후 원문 유지');
  await press('위키 해제');
  await expect(dialog()).toContainText('복구되지 않습니다');
  await submit('위키 해제');
  await expect(panel(mobile)).toHaveCount(0);
  await press('위키로 전환');
  await submit('위키로 전환');
  await expect(panel(mobile)).toContainText('Assigned to me 0');
  await link('관람객 안내').press('Enter');
  await expect(page.locator('.doc-page-title')).toHaveText('관람객 안내');
  await expect(body(page)).toContainText('전시 해설');
  await expect(panel()).toContainText('담당자 없음');
}
