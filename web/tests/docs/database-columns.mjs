import { expect } from '@playwright/test';
import { checkPendingAccess } from './database-views.mjs';

export async function databaseColumns(owner, editor, address, step) {
  const button = (scope, name) => scope.getByRole('button', { name, exact: true });
  const dialog = (scope) => scope.getByRole('dialog');
  const saved = (page) => expect(page.locator('output')).toHaveText('저장됨');
  const shot = async (page, name) => {
    if (process.env.DOCS_PAGE_SHOTS)
      await page.screenshot({ path: process.env.DOCS_PAGE_SHOTS + '/' + name + '.png' });
  };
  const modal = dialog(owner);
  const create = async (action, field, name) => {
    await button(owner, action).click();
    await modal.getByLabel(field).fill(name);
    await button(modal, action).click();
    await saved(owner);
  };
  const choose = async (column, mode, before, capture = false) => {
    await button(owner, '열 권한').press('Enter');
    await expect(modal.getByLabel('공유 회원')).toBeVisible();
    await expect(modal.getByLabel('공유 회원').locator('option')).toHaveCount(1);
    await expect(modal.getByLabel('공유 회원')).not.toContainText('@');
    await expect(modal.getByLabel('대상 열').locator('option')).toHaveCount(3);
    await modal.getByLabel('대상 열').selectOption({ label: column });
    const selector = modal.getByLabel('열 접근 범위');
    await expect(selector).toHaveValue(before);
    await expect(button(modal, '열 권한 저장')).toBeDisabled();
    await selector.selectOption(mode);
    if (capture) await shot(owner, 'settings');
    await button(modal, '열 권한 저장').press('Enter');
    await expect(modal).toHaveCount(0);
    await saved(owner);
  };
  step('문서와 세 가지 열 준비');
  await owner.setViewportSize({ width: 1380, height: 840 });
  await owner.goto(address);
  await saved(owner);
  await create('데이터베이스 만들기', '데이터베이스 이름', '순회 공연');
  await owner.locator('.doc-tree').getByText('순회 공연').click();
  await saved(owner);
  await create('행 추가', '행 제목', '개막식');
  for (const [column, value] of [['장소', '본관'], ['예산', '오십만 원'], ['담당', '기획팀']]) {
    await button(owner, '속성 추가').click();
    await modal.getByLabel('속성 이름').fill(column);
    await button(modal, '저장').click();
    await button(owner, '개막식 · ' + column + ' · 비어 있음').click();
    await modal.getByLabel(column).fill(value);
    await button(modal, '저장').click();
    await saved(owner);
  }
  await editor.goto(owner.url());
  await saved(editor);
  const table = editor.getByRole('table');
  await expect(button(editor, '열 권한')).toHaveCount(0);
  await expect(button(editor, '속성 추가')).toBeVisible();
  step('값 저장 응답을 기다리는 중 숨김 적용과 기존 입력 제거');
  await button(editor, '개막식 · 예산 · 오십만 원').click();
  await dialog(editor).getByLabel('예산').fill('미승인 금액');
  let held;
  await editor.route('**/blocks', (route) => { held = route; }, { times: 1 });
  await button(dialog(editor), '저장').click();
  await expect.poll(() => Boolean(held)).toBe(true);
  await choose('예산', 'hidden', 'inherit', true);
  const absent = async () => {
    await expect(dialog(editor)).toHaveCount(0);
    await expect(editor.locator('body')).not.toContainText(/예산|오십만 원|미승인 금액/);
    await expect(editor.locator('input[value="미승인 금액"]')).toHaveCount(0);
  };
  await absent();
  await held.continue();
  await saved(editor);
  await expect(table).toContainText('본관');
  await absent();
  await expect(button(owner, '개막식 · 예산 · 오십만 원')).toBeVisible();
  for (const action of ['구조 잠금', '페이지 복제', '속성 추가', '페이지 관리'])
    await expect(button(editor, action)).toHaveCount(0);
  step('담당 입력 중 다른 열 숨김과 검토 후 재저장');
  await choose('예산', 'inherit', 'hidden');
  await expect(table).toContainText('오십만 원');
  await button(editor, '개막식 · 담당 · 기획팀').click();
  // 기본 대화상자와 권한 확인 후 다시 열린 대화상자에서 같은 순서로 초점을 이동한다.
  const focusDraft = async () => {
    await expect(dialog(editor).locator('.dialog-heading button')).toBeFocused();
    await editor.keyboard.press('Tab');
    await expect(dialog(editor).getByLabel('담당')).toBeFocused();
  };
  await focusDraft();
  await dialog(editor).getByLabel('담당').fill('안내팀');
  await checkPendingAccess(editor, () => choose('예산', 'hidden', 'inherit'), /예산|오십만 원/, '안내팀');
  await expect(button(dialog(editor), '최신 내용 확인 후 입력 유지')).toBeVisible();
  await expect(dialog(editor).getByLabel('담당')).toHaveValue('안내팀');
  await focusDraft();
  await expect(editor.locator('body')).not.toContainText(/예산|오십만 원/);
  await button(dialog(editor), '최신 내용 확인 후 입력 유지').click();
  await button(dialog(editor), '저장').click();
  await expect(button(owner, '개막식 · 담당 · 안내팀')).toBeVisible();
  step('읽기 전용 적용과 상속 열 수정');
  await choose('장소', 'readOnly', 'inherit');
  await expect(table).toContainText('읽기 전용');
  await expect(table).toContainText('본관');
  await expect(button(editor, '개막식 · 장소 · 본관')).toHaveCount(0);
  await button(editor, '개막식 · 담당 · 안내팀').click();
  await dialog(editor).getByLabel('담당').fill('공연팀');
  await button(dialog(editor), '저장').click();
  await saved(editor);
  await expect(button(owner, '개막식 · 담당 · 공연팀')).toBeVisible();
  await shot(editor, 'table');
  step('모바일 행 재열기와 권한 복원');
  await table.getByRole('link').click();
  await saved(editor);
  await editor.setViewportSize({ width: 390, height: 820 });
  await editor.reload();
  await saved(editor);
  await expect(editor.locator('.db-panel')).toContainText('본관');
  await expect(editor.locator('.db-panel')).toContainText('읽기 전용');
  await expect(button(editor, '개막식 · 장소 · 본관')).toHaveCount(0);
  await absent();
  await shot(editor, 'row');
  await choose('장소', 'inherit', 'readOnly');
  await expect(button(editor, '개막식 · 장소 · 본관')).toBeVisible();
  await choose('예산', 'inherit', 'hidden');
  await expect(button(editor, '개막식 · 예산 · 오십만 원')).toBeVisible();
  await button(editor, '개막식 · 예산 · 오십만 원').click();
  await dialog(editor).getByLabel('예산').fill('미승인 금액');
  await choose('예산', 'hidden', 'inherit');
  await absent();
  await editor.reload();
  await saved(editor);
  await absent();
  step('권한 재조회 중 원본 보관 시 속성 이름 초안 정리');
  await choose('예산', 'inherit', 'hidden');
  await editor.goto(owner.url());
  await saved(editor);
  await button(editor, '전체 표').press('Enter');
  await button(editor, '예산').click();
  await dialog(editor).getByLabel('속성 이름').fill('미승인 금액');
  let update;
  await editor.route(
    (url) => url.searchParams.has('afterSeq') && url.pathname.includes('/docs/documents/'),
    (route) => { update = route; },
    { times: 1 },
  );
  await choose('예산', 'hidden', 'inherit');
  await expect.poll(() => Boolean(update)).toBe(true);
  await absent();
  await button(owner, '페이지 관리').click();
  await button(modal, '페이지 보관').click();
  await button(modal, '페이지 보관').click();
  await expect(owner.getByText('보관된 페이지입니다.')).toBeVisible();
  await update.continue();
  await expect(editor.getByText('보관된 페이지입니다.')).toBeVisible();
  await absent();
}
