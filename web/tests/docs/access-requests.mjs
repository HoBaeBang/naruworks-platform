import { expect } from '@playwright/test';

export async function accessRequests(owner, first, second, address, step) {
  const dialog = owner.getByRole('dialog');
  const button = (scope, name) => scope.getByRole('button', { name, exact: true });
  const press = (page, name) => button(page, name).press('Enter');
  const viewers = [first, second];
  const capture = async (page, name) => {
    if (process.env.DOCS_PAGE_SHOTS)
      await page.screenshot({
        path: process.env.DOCS_PAGE_SHOTS + '/' + name + '.png',
        style: '.grant-person small { display: none !important; }',
      });
  };
  const status = async (name) => {
    for (const page of viewers)
      await expect(page.locator('.doc-applicant strong')).toContainText(name);
  };
  const approve = async (en = false) => {
    const name = en ? 'Approve' : '승인';
    await expect(button(dialog, name)).toBeDisabled();
    await dialog
      .getByRole('checkbox', { name: en ? 'Allow original download' : '원문 다운로드 허용' })
      .press('Space');
    await press(dialog, name);
    await expect(dialog.locator('.doc-ticket')).toHaveCount(0);
  };
  await owner.setViewportSize({ width: 1360, height: 980 });
  await second.setViewportSize({ width: 390, height: 844 });
  step('문서 직접 주소에서 내용 비노출과 두 기기 열람 접수·취소·거절');
  await Promise.all([owner, ...viewers].map((page) => page.goto(address)));
  await expect(owner.locator('output')).toHaveText('저장됨');
  for (const page of viewers) {
    await expect(page.locator('output')).toHaveText('연결 종료');
    await expect(page.getByText('겨울 전시 기획안')).toHaveCount(0);
    await expect(page.locator('[contenteditable]')).toHaveCount(0);
  }
  await press(owner, '회원 공유');
  await press(first, '열람 요청');
  await status('열람 요청 접수됨');
  await expect(dialog.locator('.doc-ticket')).toContainText('서윤 · 열람');
  const number = (await first.locator('.doc-applicant code').innerText()).slice(-8);
  await expect(dialog.locator('.doc-ticket')).toContainText(number);
  await expect(dialog.locator('.doc-ticket')).not.toContainText('@');

  await press(second, '요청 취소');
  await expect(dialog.locator('.doc-ticket')).toHaveCount(0);
  await press(first, '열람 요청');
  await expect(dialog.locator('.doc-ticket')).toContainText('서윤 · 열람');
  await expect(dialog.locator('.doc-ticket')).not.toContainText(number);
  await press(dialog, '거절');
  await status('열람 거절됨');
  step('명시적인 원문 다운로드 동의와 승인 결과로 문서 열기');
  await press(first, '열람 요청');
  await status('열람 요청 접수됨');
  await expect(dialog.locator('.doc-ticket')).toContainText('서윤 · 열람');
  await capture(second, 'applicant');
  await capture(owner, 'owner');
  await approve();
  await status('열람 승인됨');
  for (const page of viewers) {
    await button(page, '문서 열기').click();
    await expect(page.locator('output')).toHaveText('보기 전용');
  }
  step('영문 모바일 다크 모드에서 추가 권한 승인과 보기 기기 실시간 반영');
  await owner.keyboard.press('Escape');
  await expect(button(owner, '회원 공유')).toBeFocused();
  await owner.setViewportSize({ width: 390, height: 844 });
  await button(owner, '회원 메뉴').click();
  for (const name of ['어둡게', 'EN']) {
    const saved = owner.waitForResponse('**/api/v1/account/profile');
    await button(owner, name).click();
    expect((await saved).ok()).toBe(true);
  }
  await expect(owner.locator('html')).toHaveAttribute('data-theme', 'dark');
  await expect(owner.locator('output')).toHaveText('Saved');
  await owner.keyboard.press('Escape');
  await button(owner, 'Share file').click();
  await press(second, '댓글 요청');
  await status('댓글 요청 접수됨');
  await expect(dialog.locator('.doc-ticket')).toContainText('Comment');
  await capture(owner, 'mobile');
  await approve(true);
  await status('댓글 승인됨');
  for (const page of viewers) {
    await expect(page.locator('.doc-review strong')).toHaveText('댓글 허용');
    await expect(button(page, '댓글 요청')).toHaveCount(0);
    await expect(page.locator('[contenteditable=true]')).toHaveCount(0);
  }
  step('편집 역할 변경 안내와 기기별 재접속');
  await press(first, '편집 요청');
  await status('편집 요청 접수됨');
  await expect(dialog.locator('.doc-ticket')).toContainText('Changes the role to editor');
  await approve(true);
  await status('편집 승인됨');
  for (const page of viewers) {
    await button(page, '문서 열기').click();
    await expect(page.locator('output')).toHaveText('저장됨');
    await expect(button(page, '회원 공유')).toHaveCount(0);
    await expect(page.locator('[contenteditable=true]').first()).toBeVisible();
  }
}
