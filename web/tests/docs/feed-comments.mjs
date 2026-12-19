import { expect } from '@playwright/test';
import { viewControls } from './database-views.mjs';

export async function feedComments(owner, guest, address, title, step) {
  const { dialog, field, shot } = viewControls(owner);
  const button = (scope, name) => scope.getByRole('button', { name, exact: true });
  const press = async (scope, name) => {
    const target = button(scope, name);
    await expect(target).toBeEnabled();
    await target.press('Enter');
  };
  const close = async (tab) => {
    await tab.keyboard.press('Escape');
    await expect(dialog(tab)).toHaveCount(0);
  };
  const row = guest.url();
  const comments = title + ' · 댓글';
  const panel = dialog(guest);
  const text = '인쇄 전 최종본을 공유해 주세요.';
  const draft = panel.getByLabel('댓글 작성');
  step('피드에서 행 페이지 구독과 댓글 전용 회원의 접근 범위');
  await press(owner, comments);
  await press(dialog(), '페이지 구독');
  await expect(button(dialog(), '페이지 구독 해제')).toBeVisible();
  await close(owner);
  await guest.goto(address);
  await expect(guest.locator('output')).toHaveText('보기 전용');
  await field('보기 형식', guest).selectOption('feed');
  const reactions = guest.locator('.db-feed-reactions');
  await expect(reactions).toContainText('읽기 전용');
  await expect(reactions.locator('button')).toHaveCount(0);
  await press(guest, comments);
  await expect(panel.locator('.thread-entry')).toHaveCount(2);
  await expect(button(panel, '해결')).toHaveCount(0);
  await draft.fill(text);
  await press(panel, '답글');
  const reply = panel.getByLabel('답글 작성');
  await reply.fill('답글 임시 저장');
  step('다른 기기의 행 반응으로 문서 순번이 바뀌어도 댓글 초안 유지');
  await owner.locator('.db-feed-reactions button').first().press('Enter');
  await expect(reactions).toContainText('좋아요 1');
  step('행 변경 후 다시 조회한 댓글에 초안 유지');
  await expect(draft).toHaveValue(text);
  await expect(reply).toHaveValue('답글 임시 저장');
  await press(panel, '답글');
  await draft.focus();
  await shot(guest, 'feed-draft');

  step('등록 응답을 두 번 잃고 댓글에 반응한 뒤 수동 재전송해도 글과 알림은 하나');
  const attempts = [];
  const path = '**/threads?*';
  await guest.route(path, async (route) => {
    const request = route.request();
    if (request.method() === 'POST' && request.postDataJSON().action === 'create') {
      attempts.push(request.postDataJSON().changeId);
      if (attempts.length <= 2) {
        expect((await route.fetch()).ok()).toBe(true);
        return route.abort();
      }
    }
    return route.continue();
  });
  await press(panel, '댓글 등록');
  await expect(panel.getByRole('alert')).toContainText('저장 결과를 확인하지 못했습니다');
  const entry = panel.locator('.thread-entry').filter({ hasText: text });
  await press(entry, '좋아요 0');
  await expect(button(entry, '좋아요 1')).toHaveAttribute('aria-pressed', 'true');
  await press(panel, '댓글 등록');
  await expect(draft).toHaveValue('');
  await guest.unroute(path);
  expect(attempts).toHaveLength(3);
  expect(new Set(attempts).size).toBe(1);
  await expect(entry).toHaveCount(1);
  await press(owner, '알림함');
  await expect(dialog().locator('li')).toHaveCount(1);
  await expect(dialog()).toContainText(title);
  await expect(dialog()).not.toContainText(text);
  await close(owner);

  step('댓글에서 제안으로 전환할 때 지연된 조회와 초안 폐기');
  const root = await guest.context().newPage();
  await root.goto(address);
  await expect(root.locator('output')).toHaveText('보기 전용');
  await press(root, '댓글');
  await dialog(root).getByLabel('댓글 작성').fill('루트 초안');
  await draft.fill('행 초안');
  const held = [];
  for (const tab of [guest, root]) {
    await tab.route('**/threads*', async (route) => {
      const response = await route.fetch();
      held.push(() => route.fulfill({ response }));
    }, { times: 1 });
  }
  await expect.poll(() => held.length).toBe(2);
  await press(owner, '회원 공유');
  const switchReview = async (comment) => {
    await press(dialog(), '변경');
    await dialog().getByLabel('댓글 허용').setChecked(comment);
    await dialog().getByLabel('제안 허용').setChecked(!comment);
    await press(dialog(), '저장');
    for (const tab of [guest, root])
      await expect(tab.locator('.doc-review strong')).toHaveText(comment ? '댓글 허용' : '제안 허용');
  };
  await switchReview(false);
  for (const tab of [guest, root]) await expect(dialog(tab).locator('textarea')).toHaveCount(0);
  await Promise.all(held.map((release) => release()));
  for (const tab of [guest, root]) {
    await expect(dialog(tab).getByText('읽기 전용', { exact: true })).toBeVisible();
    await expect(dialog(tab).getByRole('button', { name: /답글|해결$|재개/ })).toHaveCount(0);
  }
  await expect(entry).toHaveCount(1);
  await expect(button(entry, '좋아요 1')).toBeDisabled();
  await shot(guest, 'feed-read-only');
  await switchReview(true);
  await close(owner);
  for (const tab of [guest, root])
    await expect(dialog(tab).getByLabel('댓글 작성')).toHaveValue('');
  await root.close();
  await close(guest);
  await guest.goto(row);
  await expect(guest.locator('output')).toHaveText('보기 전용');
  await press(guest, '문서 도구 더보기');
  await press(guest, '댓글');
  await expect(entry).toHaveCount(1);
  await close(guest);
}
