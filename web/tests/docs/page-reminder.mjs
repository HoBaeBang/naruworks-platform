import { expect } from '@playwright/test';
import { viewControls } from './database-views.mjs';

export async function pageReminder(owner, guest, second, address, step) {
  const { dialog, saved, shot } = viewControls(owner);
  const button = (scope, name) => scope.getByRole('button', { name, exact: true });
  const press = async (scope, name) => {
    await expect(button(scope, name)).toBeEnabled();
    await button(scope, name).press('Enter');
  };
  await owner.setViewportSize({ width: 1360, height: 960 });
  await guest.setViewportSize({ width: 1360, height: 960 });
  await second.setViewportSize({ width: 390, height: 844 });
  await Promise.all([owner, guest, second].map((p) => p.goto(address)));
  await saved();
  for (const p of [guest, second]) await expect(p.locator('output')).toHaveText('보기 전용');
  step('시간대·과거 입력 검증 후 키보드로 현재 페이지의 본인 리마인더 설정');
  await press(guest, '알림함');
  const inbox = dialog(guest);
  await press(inbox, '리마인더 설정');
  const input = inbox.getByLabel('날짜와 시각');
  await expect(input).toBeFocused();
  await input.fill('2001-02-03T12:20');
  await press(inbox, '저장');
  await expect(inbox.getByRole('alert')).toContainText('미래 시각');
  await inbox.getByRole('combobox', { name: '시간대', exact: true }).selectOption('Asia/Seoul');
  await input.fill('2099-07-01T09:15');
  await press(inbox, '저장');
  await expect(inbox.locator('time')).toHaveAttribute('datetime', '2099-07-01T00:15:00Z');
  await expect(inbox).toContainText('2099-07-01 09:15 · Asia/Seoul');
  await shot(guest, 'scheduled');
  await press(owner, '알림함');
  await expect(button(dialog(), '리마인더 설정')).toBeVisible();
  await expect(dialog().locator('time')).toHaveCount(0);
  step('다른 기기의 영문 모바일 다크 모드에서 같은 시각을 확인하고 변경');
  await press(second, '회원 메뉴');
  for (const name of ['어둡게', 'EN']) {
    const profile = second.waitForResponse('**/api/v1/account/profile');
    await press(second, name);
    expect((await profile).ok()).toBe(true);
  }
  await second.keyboard.press('Escape');
  await press(second, 'Page tree');
  await press(second, 'Notifications');
  const mobile = dialog(second);
  expect(await second.evaluate(() => Intl.DateTimeFormat().resolvedOptions().timeZone)).toBe(
    'America/New_York',
  );
  await expect(mobile).toContainText('2099-07-01 09:15 · Asia/Seoul');
  await press(inbox, '시간 변경');
  await press(mobile, 'Change time');
  await expect(mobile.getByLabel('Date and time')).toHaveValue('2099-07-01T09:15');
  await mobile.getByLabel('Date and time').fill('2099-07-01T12:45');
  expect(await mobile.evaluate((el) => el.scrollWidth <= el.clientWidth)).toBe(true);
  await shot(second, 'mobile');
  await press(mobile, 'Save');
  await expect(inbox.getByRole('alert')).toContainText('다른 기기');
  await expect(button(inbox, '저장')).toBeDisabled();
  await press(inbox.locator('.page-reminder'), '닫기');
  step('도래한 루트 페이지 알림은 한 건이고 다른 기기에서 열면 읽음 처리');
  await expect(inbox.locator('li')).toHaveCount(1);
  await expect(mobile.locator('li')).toHaveCount(1);
  await expect(mobile.locator('li')).toContainText('Page reminder');
  await expect(mobile.locator('li')).toContainText('Asia/Seoul');
  await expect(inbox).toContainText('미확인 알림 · 1');
  await expect(dialog().locator('li')).toHaveCount(0);
  await shot(guest, 'due');
  await press(mobile, 'Open page');
  await expect(mobile).toHaveCount(0);
  await expect(second).toHaveURL(address);
  await expect(inbox).toContainText('미확인 알림 · 0');
  await expect(inbox.locator('.page-reminder')).toContainText('읽음');
  await expect(inbox.locator('li')).toHaveCount(1);
  await press(inbox, '리마인더 취소');
  await expect(button(inbox, '리마인더 설정')).toBeVisible();
  await expect(inbox.locator('li')).toHaveCount(0);
}
