import { expect } from '@playwright/test';
import { viewControls } from './database-views.mjs';

export async function formatSuggestions(owner, guest, address, step) {
  const { dialog, saved, shot } = viewControls(owner);
  const review = dialog();
  const panel = dialog(guest);
  const button = (scope, name) => scope.getByRole('button', { name, exact: true });
  const click = async (scope, name) => button(scope, name).click();
  const line = (page) => page.locator('.ProseMirror').first();
  const phrase = '겨울 전시 🎨';
  const text = phrase + ' · ' + phrase;
  const select = async (page) => {
    await line(page).evaluate((root, phrase) => {
      const walker = document.createTreeWalker(root.querySelector('p'), NodeFilter.SHOW_TEXT);
      let node, last;
      while ((node = walker.nextNode())) last = node;
      window.getSelection().setBaseAndExtent(last, last.length - phrase.length, last, last.length);
    }, phrase);
  };
  const openGuest = async () => {
    await select(guest);
    await click(guest, 'Suggest an edit');
    await click(panel, 'Format');
  };
  const openOwner = async () => owner.getByRole('button', { name: /^(본문 수정 )?제안$/ }).click();
  await owner.setViewportSize({ width: 1360, height: 960 });
  await guest.setViewportSize({ width: 390, height: 844 });
  await Promise.all([owner.goto(address), guest.goto(address)]);
  await saved();
  await expect(guest.locator('output')).toHaveText('보기 전용');
  await line(owner).click();
  await owner.keyboard.insertText(text);
  await expect(line(guest)).toHaveText(text);
  step('한글과 이모지의 두 번째 구절을 선택해 단축키로 굵게 지정 제안');
  await expect(guest.locator('[contenteditable=true]')).toHaveCount(0);
  await select(guest);
  await click(guest, '문서 도구 더보기');
  await expect(button(guest, '본문 수정 제안')).toBeVisible();
  await guest.keyboard.press('Control+Alt+j');
  await button(panel, '서식').press('Enter');
  await expect(panel.getByLabel('서식 종류')).toHaveValue('bold');
  await expect(panel.locator('.format-comparison blockquote')).toHaveText([phrase, phrase]);
  await expect(panel.locator('blockquote strong')).toHaveText(phrase);
  await button(panel, '제안 등록').press('Enter');
  await expect(panel.locator('article')).toContainText('굵게 지정');
  await expect(panel.getByRole('button', { name: /수락|거절/ })).toHaveCount(0);
  await expect(line(owner).locator('strong')).toHaveCount(0);
  await openOwner();
  await expect(review.locator('article blockquote strong')).toHaveText(phrase);
  await shot(owner, 'desktop');
  await button(review, '수락').press('Enter');
  for (const page of [owner, guest]) {
    await expect(line(page).locator('strong')).toHaveText(phrase);
    await expect(line(page)).toHaveText(text);
    expect(
      await line(page).evaluate((root) => root.querySelector('p').firstChild.textContent),
    ).toBe(phrase + ' · ');
  }
  await expect(button(panel, '기록 · 1')).toBeVisible();
  await guest.keyboard.press('Escape');
  step('영문 모바일 다크 화면에서 기존 굵기를 유지한 배경색을 미리 보고 제안 거절');
  await click(guest, '회원 메뉴');
  for (const name of ['어둡게', 'EN']) {
    const response = guest.waitForResponse('**/api/v1/account/profile');
    await click(guest, name);
    expect((await response).ok()).toBe(true);
  }
  await guest.keyboard.press('Escape');
  await expect(guest.locator('html')).toHaveAttribute('data-theme', 'dark');
  await expect(guest.locator('output')).toHaveText('Read only');
  await openGuest();
  await expect(button(panel, 'Submit suggestion')).toBeDisabled();
  await panel.getByLabel('Format type').selectOption('highlight');
  await click(panel, 'amber');
  await expect(panel.locator('blockquote strong')).toHaveCount(2);
  await expect(panel.locator('blockquote [data-highlight=amber]')).toHaveText(phrase);
  step('관련 없는 문단 변경과 기록 탭 전환 뒤 서식 종류와 색상 유지');
  await owner.keyboard.press('Escape');
  await owner.locator('.ProseMirror').nth(1).click();
  await owner.keyboard.insertText('별도 일정');
  await expect(guest.locator('.ProseMirror').nth(1)).toHaveText('별도 일정');
  await expect(panel.getByLabel('Format type')).toHaveValue('highlight');
  await click(panel, 'History · 1');
  await click(panel, 'Pending · 0');
  await expect(button(panel, 'amber')).toHaveAttribute('aria-pressed', 'true');
  await expect(panel.locator('blockquote [data-highlight=amber]')).toHaveText(phrase);
  await openOwner();
  expect(await panel.evaluate((el) => el.scrollWidth <= el.clientWidth)).toBe(true);
  await shot(guest, 'mobile');
  await click(panel, 'Submit suggestion');
  await expect(review.locator('article')).toContainText('배경색 지정 · 노랑');
  await click(review, '거절');
  await click(panel, 'History · 2');
  await expect(panel.getByText('Rejected', { exact: true })).toBeVisible();
  for (const page of [owner, guest]) {
    await expect(line(page).locator('[data-highlight]')).toHaveCount(0);
    await expect(line(page).locator('strong')).toHaveText(phrase);
  }
  await guest.keyboard.press('Escape');
  step('해제 제안을 받아 양쪽 실제 본문의 굵기 제거');
  await openGuest();
  await click(panel, 'Remove');
  await expect(panel.locator('blockquote').first().locator('strong')).toHaveText(phrase);
  await expect(panel.locator('blockquote').last().locator('strong')).toHaveCount(0);
  await click(panel, 'Submit suggestion');
  await expect(review.locator('article')).toContainText('굵게 해제');
  await click(review, '수락');
  await expect(button(panel, 'History · 3')).toBeVisible();
  for (const page of [guest, owner]) {
    await expect(line(page).locator('strong')).toHaveCount(0);
    await expect(line(page)).toHaveText(text);
  }
  step('직접 편집으로 같은 서식을 바꾸면 다른 기기에서 이전 제안을 기록으로 이동');
  await guest.keyboard.press('Escape');
  await openGuest();
  await click(panel, 'Submit suggestion');
  await expect(review.locator('article')).toContainText('굵게 지정');
  await owner.keyboard.press('Escape');
  await line(owner).focus();
  await select(owner);
  await expect(owner.getByRole('group', { name: '선택 서식' })).toBeVisible();
  await owner.keyboard.press('Control+b');
  await expect(line(guest).locator('strong')).toHaveText(phrase);
  await click(panel, 'History · 4');
  await expect(panel.getByText('Text or formatting changed', { exact: true })).toBeVisible();
  await expect(panel.locator('blockquote')).toHaveCount(0);
  await line(owner).click();
  await openOwner();
  await expect(button(review, '검토 중 · 0')).toBeVisible();
  await expect(button(review, '수락')).toHaveCount(0);
  step('선택한 문단의 글자가 그대로여도 원래 서식이 바뀌면 등록 차단');
  await owner.keyboard.press('Escape');
  await guest.keyboard.press('Escape');
  await openGuest();
  await panel.getByLabel('Format type').selectOption('strike');
  await expect(panel.locator('blockquote s')).toHaveText(phrase);
  await line(owner).focus();
  await select(owner);
  await expect(owner.getByRole('group', { name: '선택 서식' })).toBeVisible();
  await owner.keyboard.press('Control+b');
  await expect(line(guest).locator('strong')).toHaveCount(0);
  await expect(panel.getByText('Text changed. Close and select again.')).toBeVisible();
  await expect(button(panel, 'Submit suggestion')).toHaveCount(0);
  step('허용 회수 후 활성 서식 입력과 미리보기 제거');
  await guest.keyboard.press('Escape');
  await openGuest();
  await panel.getByLabel('Format type').selectOption('strike');
  await expect(panel.locator('blockquote s')).toHaveText(phrase);
  await click(owner, '회원 공유');
  await click(review, '변경');
  await review.getByRole('checkbox', { name: '제안 허용' }).uncheck();
  await click(review, '저장');
  await expect(panel.getByText('Read only', { exact: true })).toBeVisible();
  await expect(panel.locator('form')).toHaveCount(0);
  await expect(panel.locator('blockquote')).toHaveCount(0);
}
