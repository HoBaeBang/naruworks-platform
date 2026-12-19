import { expect } from '@playwright/test';

export async function databaseAccess(owner, editor, address, step, file, member) {
  const button = (page, name) => page.getByRole('button', { name, exact: true });
  const saved = (page) => expect(page.locator('output')).toHaveText('저장됨');
  const dialog = (page) => page.getByRole('dialog');
  const shot = async (page, name) => {
    if (process.env.DOCS_PAGE_SHOTS)
      await page.screenshot({ path: process.env.DOCS_PAGE_SHOTS + '/' + name + '.png' });
  };
  const submit = async (page, action, field, title) => {
    await button(page, action).press('Enter');
    await dialog(page).getByLabel(field).fill(title);
    await button(dialog(page), action).click();
    await saved(page);
  };
  const access = async (choice, capture = false) => {
    await button(owner, '공유 편집 권한').press('Enter');
    const modal = dialog(owner);
    await expect(button(modal, '권한 저장')).toBeDisabled();
    await modal.getByRole('radio', { name: choice, exact: true }).press('Space');
    if (capture) await shot(owner, 'access');
    await button(modal, '권한 저장').press('Enter');
    await expect(modal).toHaveCount(0);
    await saved(owner);
  };
  const toggle = async (page, action) => {
    await button(page, action).click();
    await button(dialog(page), action).click();
    await expect(dialog(page)).toHaveCount(0);
    await saved(page);
  };
  step('기존 공유 편집자가 속성 생성');
  await owner.setViewportSize({ width: 1380, height: 840 });
  await owner.goto(address);
  await saved(owner);
  await submit(owner, '하위 페이지 만들기', '페이지 제목', '공연 기획');
  await owner.locator('.doc-tree').getByText('공연 기획').click();
  await saved(owner);
  const folder = owner.url();
  await submit(owner, '데이터베이스 만들기', '데이터베이스 이름', '여름 공연');
  await owner.locator('.doc-tree').getByText('여름 공연').click();
  await saved(owner);
  const source = owner.url();
  await editor.goto(source);
  await saved(editor);
  await expect(button(editor, '공유 편집 권한')).toHaveCount(0);
  await button(editor, '속성 추가').click();
  await dialog(editor).getByLabel('속성 이름').fill('장소');
  await button(dialog(editor), '저장').click();
  await expect(button(owner, '장소')).toBeVisible();
  step('개명 전송 중 내용만 허용하고 승인 응답 유실 후 재전송');
  await button(editor, '장소').click();
  const draft = dialog(editor).getByLabel('속성 이름');
  await draft.fill('공연장');
  let held;
  await editor.route('**/blocks', (route) => { held = route; }, { times: 1 });
  await button(dialog(editor), '저장').click();
  await expect.poll(() => Boolean(held)).toBe(true);
  const attempts = [];
  await owner.route('**/blocks', async (route) => {
    attempts.push(route.request().postDataJSON());
    if (attempts.length === 1) {
      expect((await route.fetch()).ok()).toBe(true);
      await route.abort('failed');
    } else await route.continue();
  });
  await access('내용만 편집', true);
  await owner.unroute('**/blocks');
  expect(attempts).toHaveLength(2);
  expect(attempts[1]).toEqual(attempts[0]);
  await held.continue();
  await expect(dialog(editor).getByRole('alert')).toContainText('내용만 편집');
  await expect(draft).toHaveValue('공연장');
  await expect(button(dialog(editor), '속성 삭제')).toBeDisabled();
  await expect(button(dialog(editor), '저장')).toBeDisabled();
  await shot(editor, 'draft');
  await access('내용과 구조 편집');
  await button(dialog(editor), '최신 내용 확인 후 입력 유지').click();
  await button(dialog(editor), '저장').click();
  await expect(button(owner, '공연장')).toBeVisible();
  step('원본 개명 중 권한 변경과 재승인');
  await button(editor, '제목 변경').click();
  const name = dialog(editor).getByLabel('페이지 제목');
  await name.fill('가을 공연');
  await access('내용만 편집');
  await expect(dialog(editor).getByRole('alert')).toContainText('구조 편집 권한');
  await expect(name).toHaveValue('가을 공연');
  await expect(button(dialog(editor), '제목 변경')).toBeDisabled();
  await access('내용과 구조 편집');
  await button(dialog(editor), '최신 내용 확인 후 입력 유지').click();
  await button(dialog(editor), '제목 변경').click();
  await expect(owner.locator('.doc-page-title')).toHaveText('가을 공연');
  step('공유 편집자가 잠근 원본에서 소유자가 권한을 회수하고 잠금 해제');
  await toggle(editor, '구조 잠금');
  await expect(button(owner, '구조 잠금 해제')).toBeVisible();
  await access('내용만 편집');
  const status = editor.getByText('공유 편집자는 내용만 편집', { exact: true });
  await expect(status).toBeVisible();
  for (const action of ['구조 잠금 해제', '제목 변경', '페이지 이동', '페이지 복제', '페이지 관리'])
    await expect(button(editor, action)).toHaveCount(0);
  await toggle(owner, '구조 잠금 해제');
  await expect(editor.getByText('DB 구조 잠김', { exact: true })).toHaveCount(0);
  await expect(button(editor, '속성 추가')).toHaveCount(0);
  await expect(button(owner, '속성 추가')).toBeVisible();
  step('좁은 화면에서 행 추가와 제목·본문·값 편집');
  await editor.setViewportSize({ width: 390, height: 820 });
  await editor.reload();
  await saved(editor);
  await button(editor, '문서 도구 더보기').click();
  await submit(editor, '행 추가', '행 제목', '독주회');
  await button(editor, '독주회 · 공연장 · 비어 있음').click();
  await dialog(editor).getByLabel('공연장').fill('본관');
  await button(dialog(editor), '저장').click();
  await saved(editor);
  await editor.reload();
  await saved(editor);
  await shot(editor, 'mobile');
  await editor.getByRole('table').getByRole('link').click();
  await saved(editor);
  await expect(status).toBeVisible();
  await button(editor, '문서 도구 더보기').click();
  await expect(button(editor, '페이지 관리')).toHaveCount(0);
  await submit(editor, '제목 변경', '페이지 제목', '피아노 독주회');
  await editor.locator('.ProseMirror').first().fill('저녁 7시');
  await saved(editor);
  await expect(button(owner, '피아노 독주회 · 공연장 · 본관')).toBeVisible();
  await editor.goto(folder);
  await saved(editor);
  await button(editor, '문서 도구 더보기').click();
  for (const action of ['페이지 관리', '페이지 이동', '페이지 복제'])
    await expect(button(editor, action)).toHaveCount(0);
  step('드라이브 공유 회수 시 대화상자와 초안 정리');
  await editor.goto(source);
  await saved(editor);
  await button(editor, '피아노 독주회 · 공연장 · 본관').click();
  await dialog(editor).getByLabel('공연장').fill('미승인 자료');
  const origin = new URL(address).origin;
  const session = await owner.request.get(origin + '/api/v1/auth/session');
  const result = await owner.request.delete(origin + '/api/v1/drive/files/' + file + '/shares/' + member, {
    headers: { 'x-csrf-token': session.headers()['x-csrf-token'] },
  });
  expect(result.status()).toBe(204);
  await expect(editor.locator('output')).toHaveText('연결 종료', { timeout: 10000 });
  await expect(editor.locator('.db-panel,.doc-tree,.doc-page-title,[role=dialog]')).toHaveCount(0);
  await expect(editor.locator('input[value="미승인 자료"]')).toHaveCount(0);
}
