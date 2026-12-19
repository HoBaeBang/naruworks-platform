import { expect } from '@playwright/test';
import { viewControls } from './database-views.mjs';
import { feedComments } from './feed-comments.mjs';

export async function pageThreads(owner, guest, address, step) {
  const { add, source, panel, dialog, field, press, submit, saved, shot } = viewControls(owner);
  const button = (page, name) => page.getByRole('button', { name, exact: true });
  const click = async (page, name) => button(page, name).click();
  const open = async (page, name = '댓글') => {
    await button(page, name).press('Enter');
    await expect(dialog(page).locator('.thread-filter')).toBeVisible();
  };
  const close = async (page) => {
    await page.keyboard.press('Escape');
    await expect(dialog(page)).toHaveCount(0);
  };
  const post = async (page, text, reply = false) => {
    const field = dialog(page).getByLabel(reply ? '답글 작성' : '댓글 작성');
    await field.fill(text);
    await button(dialog(page), reply ? '답글 등록' : '댓글 등록').press('Enter');
    await expect(dialog(page).getByText(text, { exact: true })).toBeVisible();
  };
  await owner.setViewportSize({ width: 1360, height: 960 });
  await guest.setViewportSize({ width: 390, height: 844 });
  await Promise.all([owner.goto(address), guest.goto(address)]);
  await saved();
  await expect(guest.locator('output')).toHaveText('보기 전용');
  step('루트 댓글 작성 권한과 공백·길이·스크립트 방지');
  await expect(guest.locator('.doc-review strong')).toHaveText('댓글 허용');
  await click(guest, '문서 도구 더보기');
  for (const name of ['복원 ZIP', '버전 기록', '회원 공유', '위키로 전환', '보관함과 휴지통'])
    await expect(button(guest, name)).toHaveCount(0);
  await expect(button(guest, '문서에서 찾기')).toHaveCount(1);
  await shot(guest, 'viewer');
  await open(guest);
  const box = dialog(guest).getByLabel('댓글 작성');
  for (const value of ['  ', '가'.repeat(2001)]) {
    await box.fill(value);
    await expect(button(dialog(guest), '댓글 등록')).toBeDisabled();
  }
  const plain = '<img src=x onerror=alert(1)>';
  await post(guest, plain);
  await expect(dialog(guest).locator('img')).toHaveCount(0);
  await close(guest);
  await expect(button(guest, '댓글')).toBeFocused();
  await expect(button(guest, '문서에서 찾기')).toHaveCount(1);
  await expect(guest.locator('[contenteditable=true]')).toHaveCount(0);
  await open(owner);
  await expect(dialog().getByText(plain, { exact: true })).toBeVisible();
  await close(owner);
  step('인라인 표 피드에서 작성한 댓글과 행 페이지가 같은 스레드를 사용');
  await add(source);
  await press('행 추가', owner, panel());
  const title = '전시 도록 인쇄';
  await dialog().getByLabel('행 제목').fill(title);
  await submit('행 추가');
  await field('보기 형식').selectOption('feed');
  const card = owner.locator('.db-card').filter({ hasText: title });
  const link = card.getByRole('link', { name: title });
  await expect(link).toBeVisible();
  const route = await link.getAttribute('href');
  await guest.goto(new URL(route, address).href);
  await expect(guest.locator('output')).toHaveText('보기 전용');
  await click(guest, '문서 도구 더보기');
  await open(guest);
  await open(owner, title + ' · 댓글');
  await expect(dialog().getByText(plain)).toHaveCount(0);
  const first = '도록 표지 색상을 오늘 확정할 수 있을까요?';
  const answer = '인쇄소에서 시안을 받았습니다. 오후에 함께 확인해요.';
  let retried = 0;
  await owner.route('**/threads?*', async (route) => {
    if (route.request().method() === 'POST' && ++retried === 1) {
      expect((await route.fetch()).ok()).toBe(true);
      return route.abort();
    }
    return route.continue();
  });
  await post(owner, first);
  await expect.poll(() => retried).toBe(2);
  await owner.unroute('**/threads?*');
  await expect(dialog(guest).getByText(first)).toBeVisible();
  await expect(button(dialog(guest), '해결')).toHaveCount(0);
  await click(dialog(guest), '답글');
  await post(guest, answer, true);
  await expect(dialog().getByText(answer)).toBeVisible();
  await click(dialog().locator('.thread-entry').last(), '응원해요 0');
  await expect(button(dialog().locator('.thread-entry').last(), '응원해요 1')).toHaveAttribute(
    'aria-pressed',
    'true',
  );
  await expect(button(dialog(guest).locator('.thread-entry').last(), '응원해요 1')).toHaveAttribute(
    'aria-pressed',
    'false',
  );
  await expect(dialog().locator('.thread-entry')).toHaveCount(2);
  await shot(owner, 'feed');
  step('해결·재개와 새로고침 뒤 답글과 반응 유지');
  await click(dialog(), '해결');
  await expect(button(dialog(), '재개')).toBeVisible();
  await expect(button(dialog(guest), '해결됨 · 1')).toBeVisible();
  await click(dialog(guest), '해결됨 · 1');
  await expect(dialog(guest).getByText(answer)).toBeVisible();
  await expect(button(dialog(guest), '답글')).toHaveCount(0);
  await click(dialog(), '재개');
  await expect(dialog().getByText(first)).toBeVisible();
  await close(owner);
  await guest.reload();
  await expect(guest.locator('output')).toHaveText('보기 전용');
  await click(guest, '문서 도구 더보기');
  await open(guest);
  await expect(dialog(guest).getByText(answer)).toBeVisible();
  await close(guest);
  await feedComments(owner, guest, address, title, step);
  step('영문 모바일 다크 모드와 댓글 작성 권한·원문 회수');
  await click(guest, '회원 메뉴');
  for (const name of ['어둡게', 'EN']) {
    const saved = guest.waitForResponse('**/api/v1/account/profile');
    await click(guest, name);
    expect((await saved).ok()).toBe(true);
  }
  await expect(guest.locator('html')).toHaveAttribute('data-theme', 'dark');
  await guest.keyboard.press('Escape');
  await open(guest, 'Comments');
  await expect(button(dialog(guest), 'Reply')).toHaveCount(2);
  await expect(button(dialog(guest).locator('.thread').filter({ hasText: answer }), 'Reply')).toBeVisible();
  expect(await dialog(guest).evaluate((el) => el.scrollWidth <= el.clientWidth)).toBe(true);
  await shot(guest, 'mobile');
  await click(owner, '회원 공유');
  await click(dialog(), '변경');
  await dialog().getByLabel('댓글 허용').uncheck();
  await click(dialog(), '저장');
  await expect(guest.locator('.doc-review')).toHaveCount(0);
  if (!(await dialog(guest).isVisible())) await open(guest, 'Comments');
  await expect(dialog(guest).getByText('Read only', { exact: true })).toBeVisible();
  await expect(dialog(guest).locator('textarea')).toHaveCount(0);
  await expect(dialog(guest).getByText(answer)).toBeVisible();
  await click(dialog(), '변경');
  await click(dialog(), '공유 취소');
  await click(dialog(), '공유 취소');
  await expect(guest.locator('.ProseMirror')).toHaveCount(0);
  await expect(guest.locator('.doc-threads')).toHaveCount(0);
  await expect(guest.getByText(answer)).toHaveCount(0);
}
