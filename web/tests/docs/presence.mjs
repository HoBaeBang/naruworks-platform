import { expect } from '@playwright/test';
import { viewControls } from './database-views.mjs';

export async function livePresence(owner, guest, mobile, address, step) {
  const { saved, shot, dialog } = viewControls(owner);
  const button = (page, name) => page.getByRole('button', { name, exact: true });
  const press = async (page, name) => {
    await expect(button(page, name)).toBeEnabled();
    await button(page, name).press('Enter');
  };
  const label = '이 페이지 접속자';
  await guest.addInitScript(() => {
    window.WebSocket = class extends WebSocket {
      constructor(...args) {
        super(...args);
        if (this.url.endsWith('/live')) window.disconnectDocument = () => this.close();
      }
    };
  });
  await owner.setViewportSize({ width: 1360, height: 960 });
  await guest.setViewportSize({ width: 1360, height: 960 });
  await mobile.setViewportSize({ width: 390, height: 844 });
  await Promise.all([owner, guest, mobile].map((p) => p.goto(address)));
  await saved();
  step('두 회원의 연결 세 개를 구분해 표시');
  await expect(button(owner, label)).toHaveText('2');
  await press(owner, label);
  const roster = dialog().locator('.doc-roster');
  await expect(roster).toContainText('2명 · 연결 3개');
  await expect(roster.locator('li')).toHaveCount(2);
  await expect(roster.locator('li').first()).toContainText('지민나연결 1개');
  await expect(roster.locator('li').last()).toContainText('서윤연결 2개');
  await shot(owner, 'desktop');
  await press(mobile, '회원 메뉴');
  for (const name of ['어둡게', 'EN']) {
    const req = mobile.waitForResponse('**/api/v1/account/profile');
    await press(mobile, name);
    expect((await req).ok()).toBe(true);
  }
  await mobile.keyboard.press('Escape');
  await press(mobile, 'More document tools');
  await press(mobile, 'People on this page');
  const panel = dialog(mobile).locator('.doc-roster');
  await expect(panel).toContainText('2 people · 3 connections');
  await expect(panel.locator('li').first()).toContainText('서윤You2 connections');
  expect(await dialog(mobile).evaluate((el) => el.scrollWidth <= el.clientWidth)).toBe(true);
  await shot(mobile, 'mobile');
  step('기존 연결이 닫히면 즉시 명단 제거 후 재연결');
  await press(guest, label);
  await expect(dialog(guest)).toContainText('2명 · 연결 3개');
  // 빈 명단과 재연결 상태를 거치는 모든 프레임에서 본문의 시작 위치를 확인한다.
  await guest.evaluate(() => {
    const tools = document.querySelector('.doc-tools');
    window.toolbarHeights = [tools.offsetHeight];
    new ResizeObserver(() => window.toolbarHeights.push(tools.offsetHeight)).observe(tools);
    window.disconnectDocument();
  });
  await expect(dialog(guest)).toHaveCount(0);
  await press(guest, label);
  await expect(dialog(guest)).toContainText('2명 · 연결 3개');
  expect(await guest.evaluate(() => new Set(window.toolbarHeights).size)).toBe(1);
  await guest.close();
  await expect(roster).toContainText('2명 · 연결 2개');
  await expect(panel).toContainText('2 people · 2 connections');
  await owner.keyboard.press('Escape');
  await expect(button(owner, label)).toBeFocused();
  await shot(owner, 'toolbar');
  const height = await owner.locator('.doc-tools').evaluate((el) => el.offsetHeight);
  step('원문 공유 회수 시 양쪽 명단에서 이전 연결 제거');
  await press(owner, '회원 공유');
  await press(dialog(), '변경');
  await press(dialog(), '공유 취소');
  await press(dialog(), '공유 취소');
  await expect(panel).toHaveCount(0);
  await expect(button(mobile, 'People on this page')).toHaveCount(0);
  await expect(button(owner, label)).toHaveText('1');
  expect(await owner.locator('.doc-tools').evaluate((el) => el.offsetHeight)).toBe(height);
}
