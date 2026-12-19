import { expect } from '@playwright/test';
import { viewControls } from './database-views.mjs';

export async function pageSubscriptions(owner, guest, second, address, step) {
  const { dialog, saved, shot } = viewControls(owner);
  const button = (scope, name) => scope.getByRole('button', { name, exact: true });
  const press = async (scope, name) => {
    await expect(button(scope, name)).toBeEnabled();
    await button(scope, name).press('Enter');
  };
  const close = async (page) => {
    await page.keyboard.press('Escape');
    await expect(dialog(page)).toHaveCount(0);
  };
  const subscribe = '페이지 구독';
  const unsubscribe = '페이지 구독 해제';
  const post = async (text, reply = false) => {
    if (reply) await press(dialog(), '답글');
    await dialog()
      .getByLabel(reply ? '답글 작성' : '댓글 작성')
      .fill(text);
    await press(dialog(), reply ? '답글 등록' : '댓글 등록');
    await expect(dialog().locator('.thread-entry').getByText(text, { exact: true })).toBeVisible();
  };
  await owner.setViewportSize({ width: 1360, height: 960 });
  await guest.setViewportSize({ width: 1360, height: 960 });
  await second.setViewportSize({ width: 390, height: 844 });
  await Promise.all([owner, guest, second].map((page) => page.goto(address)));
  await saved();
  for (const page of [guest, second]) await expect(page.locator('output')).toHaveText('보기 전용');
  step('키보드로 구독하고 같은 회원의 다른 기기에 반영');
  await press(second, '문서 도구 더보기');
  await press(second, '댓글');
  await expect(button(dialog(second), subscribe)).toBeVisible();
  await press(guest, '댓글');
  await press(dialog(guest), subscribe);
  for (const page of [guest, second])
    await expect(button(dialog(page), unsubscribe)).toHaveAttribute('aria-pressed', 'true');
  await close(second);
  await press(owner, '댓글');
  await expect(button(dialog(), subscribe)).toBeVisible();
  const question = '가을 전시 안내문을 검토해 주세요.';
  const reply = '개막일을 금요일로 바꾸었습니다.';
  await post(question);
  await post(reply, true);
  await press(dialog(), '해결');
  await expect(button(dialog(), '해결됨 · 1')).toBeVisible();
  await expect(button(dialog(guest), '해결됨 · 1')).toBeVisible();
  await press(dialog(guest), '해결됨 · 1');
  await expect(dialog(guest).locator('.thread-entry')).toHaveCount(2);
  await shot(guest, 'subscription');
  await close(guest);
  step('댓글과 답글을 구분하고 읽음 수를 다른 기기에서도 확인');
  await press(guest, '알림함');
  const inbox = dialog(guest);
  await expect(inbox).toContainText('미확인 알림 · 2');
  await expect(inbox.locator('li')).toHaveCount(2);
  await expect(inbox).toContainText('새 답글');
  await expect(inbox).toContainText('새 댓글');
  await expect(inbox).not.toContainText(question);
  await shot(guest, 'inbox');
  step('읽음 처리 중 전환할 다른 문서를 만들고 원래 알림함으로 복귀');
  await close(guest);
  await guest.setViewportSize({ width: 390, height: 844 });
  await press(guest, '새 문서');
  const other = '전시 비품 목록';
  await dialog(guest).locator('input').fill(other);
  const created = guest.waitForResponse(
    (response) =>
      response.request().method() === 'POST' && response.url().endsWith('/api/v1/docs/documents'),
  );
  await press(dialog(guest), '문서 만들기');
  const creation = await created;
  expect(creation.ok()).toBe(true);
  const { documentId } = await creation.json();
  const destination = new URL('/docs/' + documentId, address).href;
  const expectOtherDocument = async () => {
    // 생성 응답 직후에는 원래 편집기와 생성 창에 ‘문서 제목’ 입력란이 하나씩 있다.
    await expect(guest).toHaveURL(destination);
    await expect(dialog(guest)).toHaveCount(0);
    await expect(guest.getByLabel('문서 제목')).toHaveValue(other);
    await saved(guest);
  };
  await expectOtherDocument();
  await guest.setViewportSize({ width: 1360, height: 960 });
  await guest.goBack();
  await expect(guest).toHaveURL(address);
  await expect(guest.locator('output')).toHaveText('보기 전용');
  await press(guest, '알림함');
  await expect(inbox.locator('li')).toHaveCount(2);
  await press(second, '회원 메뉴');
  for (const name of ['어둡게', 'EN']) {
    const profile = second.waitForResponse('**/api/v1/account/profile');
    await press(second, name);
    expect((await profile).ok()).toBe(true);
  }
  await second.keyboard.press('Escape');
  await press(second, 'Page tree');
  await press(second, 'Notifications');
  await expect(dialog(second)).toContainText('Unread in this document · 2');
  await expect(dialog(second)).toContainText('New reply');
  expect(await dialog(second).evaluate((el) => el.scrollWidth <= el.clientWidth)).toBe(true);
  await shot(second, 'mobile');
  await button(inbox, '읽음 표시').last().press('Enter');
  await expect(dialog(second)).toContainText('Unread in this document · 1');
  step('다른 문서로 전환한 뒤 도착한 읽음 응답이 기존 댓글을 열지 않음');
  await press(dialog(), '진행 중 · 0');
  await post('행사 포스터도 확인해 주세요.');
  await expect(inbox.locator('li')).toHaveCount(3);
  await expect(dialog(second)).toContainText('Unread in this document · 2');
  let complete;
  await guest.route(
    '**/notifications/*/read',
    async (route) => {
      const response = await route.fetch();
      expect(response.ok()).toBe(true);
      complete = () => route.fulfill({ response });
    },
    { times: 1 },
  );
  await button(inbox, '댓글 열기').first().press('Enter');
  await expect.poll(() => Boolean(complete)).toBe(true);
  await guest.goForward();
  await expectOtherDocument();
  await complete();
  await expect(dialog(second)).toContainText('Unread in this document · 1');
  await press(guest, '알림함');
  await expect(inbox).toContainText('표시할 알림이 없습니다.');
  await expect(guest).toHaveURL(destination);
  await close(guest);
  await guest.goBack();
  await expect(guest).toHaveURL(address);
  await expect(guest.locator('output')).toHaveText('보기 전용');
  await press(guest, '알림함');
  await expect(inbox.locator('li')).toHaveCount(3);
  await expect(inbox).toContainText('미확인 알림 · 1');
  await expect(button(inbox, '읽음 표시')).toHaveCount(1);
  step('해결된 스레드의 해당 답글로 바로 이동');
  const replyNotice = dialog(second).locator('li').filter({ hasText: 'New reply' });
  await press(replyNotice, 'Open comment');
  await expect(dialog(second).locator('.thread-entry:focus')).toContainText(reply);
  await expect(inbox).toContainText('미확인 알림 · 0');
  step('다른 기기에서 해제한 뒤 이전 읽음 응답이 돌아와도 이동하지 않음');
  let release;
  const held = new Promise((resolve) => {
    release = resolve;
  });
  let captured;
  const started = new Promise((resolve) => {
    captured = resolve;
  });
  await guest.route('**/notifications/*/read', async (route) => {
    const response = await route.fetch();
    captured();
    await held;
    await route.fulfill({ response });
  });
  await expect(button(inbox, '읽음 표시')).toHaveCount(0);
  await button(inbox, '댓글 열기').first().press('Enter');
  await started;
  await press(dialog(second), 'Unsubscribe from page');
  await expect(button(dialog(second), 'Subscribe to page')).toBeVisible();
  release();
  await expect(inbox).toContainText('표시할 알림이 없습니다.');
  await expect(inbox.getByRole('alert')).toBeVisible();
  await expect(inbox.locator('.thread-entry')).toHaveCount(0);
  await close(guest);
  await press(guest, '댓글');
  await expect(button(dialog(guest), subscribe)).toBeVisible();
}
