import { expect } from '@playwright/test';

const button = (page, name) => page.getByRole('button', { name, exact: true });
const output = (page, state = '저장됨') =>
  expect(page.locator('output')).toHaveText(state, { timeout: 10000 });
const link = (page, name) => page.locator('.doc-tree').getByRole('link', { name, exact: true });
const text = (page) => page.locator('.ProseMirror').first();

async function manage(page, action) {
  const dialog = page.getByRole('dialog');
  if (action === '잠금 해제') await button(page, action).click();
  else {
    await button(page, '페이지 관리').press('Enter');
    await button(dialog, action).click();
  }
  await button(dialog, action).click();
  await output(page, action === '잠금 해제' ? '저장됨' : '보기 전용');
}

export async function pageState(page, guest, other, address, step, shot) {
  const original = page.url();
  await link(guest, '오시는 길').click();
  await expect(guest.locator('.doc-page-title')).toHaveText('오시는 길');
  const child = guest.url();
  const connections = [];
  await other.routeWebSocket('**/live', (socket) => {
    connections.push([socket, socket.connectToServer()]);
  });
  await other.goto(child);
  await output(other);
  step('상위 잠금과 해제, 본문·실행 취소 도구 복귀');
  await manage(page, '페이지 잠금');
  await output(other, '보기 전용');
  await expect(text(page)).toHaveAttribute('contenteditable', 'false');
  await expect(text(other)).toHaveAttribute('contenteditable', 'false');
  await expect(other.getByText('상위 페이지 잠금')).toBeVisible();
  await expect(button(other, '잠금 해제')).toHaveCount(0);
  await expect.poll(() => connections.length).toBe(1);
  await Promise.all(connections[0].map((socket) => socket.close()));
  await expect.poll(() => connections.length).toBe(2);
  await output(other, '보기 전용');
  await expect(text(other)).toHaveAttribute('contenteditable', 'false');
  await expect(button(guest, '페이지 관리')).toHaveCount(0);
  await shot('locked');
  await manage(page, '잠금 해제');
  await output(other);
  await expect(text(other)).toBeEditable();
  await expect(button(page, '실행 취소')).toBeEnabled();
  await text(page).fill('전시 안내는 로비에서 확인해 주세요.');
  await output(page);
  await button(page, '실행 취소').click();
  await output(page);
  await expect(text(page)).toHaveText('미승인 관람 안내');

  // 상위 페이지의 실행 취소는 자손 화면에 보이지 않는다. 그 뒤 저장한 자손 본문으로
  // 열람자가 최신 순번을 반영했는지 확인한다. 조회 중에도 ‘보기 전용’ 표시는 유지된다.
  const directions = '지하철 3번 출구에서 안내 표지를 따라 5분 정도 걸어오세요.';
  await text(other).fill(directions);
  await output(other);

  for (const [action, restore] of [
    ['페이지 보관', '보관 해제'],
    ['휴지통으로 이동', '복원'],
  ]) {
    step(action + ' 후 열린 자손·발표 화면과 이전 주소 정리');
    await expect(text(guest)).toHaveText(directions);
    await output(guest, '보기 전용');
    await button(guest, '발표 시작').click();
    await expect(guest.locator('.doc-stage')).toContainText(directions);
    await manage(page, action);
    for (const tab of [guest, other]) {
      await expect(tab.locator('.page-inactive')).toBeVisible({ timeout: 10000 });
      await expect(tab.locator('.doc-stage,.doc-page-title,.ProseMirror,.doc-tree')).toHaveCount(0);
      await expect(tab.locator('body')).not.toContainText('지하철');
    }
    await guest.reload();
    await expect(guest.locator('.page-inactive')).toBeVisible();
    await expect(guest.locator('body')).not.toContainText('지하철');
    await page.getByRole('link', { name: '문서 첫 페이지로 이동' }).click();
    await output(page);
    await expect(link(page, '관람 안내')).toHaveCount(0);
    await expect(link(page, '오시는 길')).toHaveCount(0);
    await button(page, '보관함과 휴지통').click();
    const dialog = page.getByRole('dialog');
    if (restore === '복원') await shot('restore');
    await button(dialog, '관람 안내 ' + restore).click();
    await button(dialog, restore).click();
    await output(page);
    await expect(link(page, '관람 안내')).toBeVisible();
    await expect(text(guest)).toContainText('지하철', { timeout: 10000 });
    await expect(text(other)).toBeEditable({ timeout: 10000 });
    await page.goto(original);
    await output(page);
    await expect(text(page)).toHaveText('미승인 관람 안내');
  }
  await other.goto(address);
  await output(other);
  await guest.goto(original);
  await output(guest, '보기 전용');
}

export async function pendingState(page, guest, address, file, member, originalText) {
  const api = new URL('/api/v1/', address).href;
  const session = await page.request.get(api + 'auth/session');
  const grant = await page.request.put(api + 'drive/files/' + file + '/shares/' + member, {
    headers: { 'x-csrf-token': session.headers()['x-csrf-token'] },
    data: { role: 'edit', downloadAllowed: true },
  });
  expect(grant.ok()).toBe(true);
  await guest.goto(page.url());
  await output(guest);
  let pending;
  await guest.route(
    '**/changes',
    (route) => {
      pending = route;
    },
    { times: 1 },
  );
  await text(guest).fill('회수 전 미승인 본문');
  await expect.poll(() => Boolean(pending)).toBe(true);
  await expect(button(guest, '페이지 관리')).toBeDisabled();
  await manage(page, '페이지 잠금');
  const rejection = await pending.fetch();
  expect(rejection.status()).toBe(409);
  await pending.fulfill({ response: rejection });
  await output(guest, '저장 보류');
  await expect(text(guest)).toHaveText('회수 전 미승인 본문');
  await manage(page, '잠금 해제');
  await expect(text(page)).toHaveText(originalText);
}
