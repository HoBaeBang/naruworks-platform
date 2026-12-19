import { expect } from '@playwright/test';

const button = (page, name) => page.getByRole('button', { name, exact: true });
const output = (page, state = '저장됨') =>
  expect(page.locator('output')).toHaveText(state, { timeout: 10000 });
const link = (page, name) => page.locator('.doc-tree').getByRole('link', { name, exact: true });
const text = (page) => page.locator('.ProseMirror').first();

// 각 탭이 변경 알림을 받은 뒤 실제 조회 한 건만 대기시킨다.
async function holdRead(tab) {
  let held;
  await tab.route(
    /&afterSeq=\d+$/,
    (route) => {
      held = route;
    },
    { times: 1 },
  );
  return async (seq) => {
    await expect.poll(() => Boolean(held)).toBe(true);
    const response = await held.fetch();
    expect(response.status()).toBe(200);
    expect((await response.json()).headSeq).toBe(seq);
    await held.fulfill({ response });
  };
}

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
  step('변경 알림 후 최신 본문을 받을 때까지 새 발표와 열린 관리 창의 제출 차단');
  const present = button(guest, '발표 시작');
  await expect(present).toBeEnabled();
  const deliverGuest = await holdRead(guest);
  await text(page).fill('전시 안내는 로비에서 확인해 주세요.');
  await output(page);
  await button(page, '실행 취소').click();
  await output(page);
  await expect(text(page)).toHaveText('미승인 관람 안내');

  const dialog = page.getByRole('dialog');
  const confirm = button(dialog, '페이지 잠금');
  await button(page, '페이지 관리').press('Enter');
  await confirm.click();
  await expect(confirm).toBeEnabled();
  const deliverParent = await holdRead(page);
  const saved = other.waitForResponse('**/changes');
  const directions = '지하철 3번 출구에서 안내 표지를 따라 5분 정도 걸어오세요.';
  await text(other).fill(directions);
  await output(other);
  const receipt = await saved;
  expect(receipt.status()).toBe(200);
  const { seq } = await receipt.json();
  await expect(present).toBeDisabled();
  await expect(present).toHaveAttribute('title', '최신 변경 사항을 불러오는 중입니다.');
  await expect(confirm).toBeDisabled();
  await deliverGuest(seq);
  await expect(text(guest)).toHaveText(directions);
  await expect(present).toBeEnabled();
  await expect(confirm).toBeDisabled();
  await deliverParent(seq);
  await expect(dialog.getByRole('alert')).toContainText('문서가 변경되었거나');
  await expect(confirm).toHaveCount(0);
  await expect(text(other)).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(button(page, '페이지 관리')).toBeEnabled();

  for (const [action, restore] of [
    ['페이지 보관', '보관 해제'],
    ['휴지통으로 이동', '복원'],
  ]) {
    step(action + ' 후 열린 자손·발표 화면과 이전 주소 정리');
    await expect(text(guest)).toHaveText(directions);
    await output(guest, '보기 전용');
    await present.click();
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
    if (restore === '복원') await page.setViewportSize({ width: 360, height: 840 });
    await page.getByRole('link', { name: '문서 첫 페이지로 이동' }).click();
    if (restore === '복원') {
      await button(page, '문서 도구 더보기').press('Enter');
      await button(page, '페이지 트리').click();
    }
    await output(page);
    await expect(link(page, '관람 안내')).toHaveCount(0);
    await expect(link(page, '오시는 길')).toHaveCount(0);
    if (restore === '복원') await page.keyboard.press('Escape');
    await button(page, '보관함과 휴지통').click();
    const dialog = page.getByRole('dialog');
    if (restore === '복원') await shot('restore');
    await button(dialog, '관람 안내 ' + restore).click();
    await button(dialog, restore).click();
    await output(page);
    if (restore === '복원') await button(page, '페이지 트리').click();
    await expect(link(page, '관람 안내')).toBeVisible();
    await expect(text(guest)).toContainText('지하철', { timeout: 10000 });
    await expect(text(other)).toBeEditable({ timeout: 10000 });
    if (restore === '복원') await page.setViewportSize({ width: 1360, height: 860 });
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
  await guest.setViewportSize({ width: 390, height: 844 });
  await expect(text(guest)).toBeFocused();
  await expect(guest.locator('.doc-input-bar')).toBeVisible();
  await manage(page, '페이지 잠금');
  const rejection = await pending.fetch();
  expect(rejection.status()).toBe(409);
  await pending.fulfill({ response: rejection });
  await output(guest, '저장 보류');
  await expect(guest.locator('.doc-input-bar')).toHaveCount(0);
  await expect(text(guest)).toHaveText('회수 전 미승인 본문');
  await manage(page, '잠금 해제');
  await expect(text(page)).toHaveText(originalText);
}
