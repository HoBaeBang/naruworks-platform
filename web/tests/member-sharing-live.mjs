import { expect } from '@playwright/test';
import { trashAndRestore, upload } from './drive-browser.mjs';

export async function memberSharing(owner, guest, recipient, step) {
  const name = '회의 기록.txt';
  const original = '회의는 오전에 진행합니다.';
  const updated = '회의는 오후에 진행합니다.';
  const click = (scope, name) => scope.getByRole('button', { name, exact: true }).click();
  const shared = guest.getByRole('link', { name: '공유받은 파일' });
  const dialog = owner.getByRole('dialog');
  const role = dialog.getByRole('combobox', { name: '권한' });
  const editor = guest.getByRole('textbox', { name: '파일 내용' });
  step('소유자 파일 업로드');
  const { id } = await upload(owner, name, 'text/plain', Buffer.from(original));
  const path = new URL('/api/v1/drive/files/' + id, guest.url());
  const status = async (action) => (await guest.request.get(path.href + '/' + action)).status();

  async function expectAccessBlocked() {
    const [rejected] = await Promise.all([
      guest.waitForResponse('**/drive/files/' + id + '/revisions'),
      click(guest, '저장'),
    ]);
    expect(rejected.status()).toBe(404);
    await expect(guest.getByText(/편집 권한을 확인/)).toBeVisible();
    await expect(editor).toHaveCount(0);
    for (const action of ['view', 'edit-content', 'download'])
      expect(await status(action)).toBe(404);
    await guest.reload();
    await expect(guest.getByText('공유받은 파일이 없습니다.')).toBeVisible();
  }

  async function revokeSelected() {
    await click(owner, '회원 공유');
    await click(dialog, '변경');
    await click(dialog, '공유 취소');
    await click(dialog, '공유 취소');
    await expect(dialog.getByText('공유 중인 회원 0명')).toBeVisible();
  }

  step('회원 검색과 기본 보기 권한');
  await click(owner, name);
  await click(owner, '회원 공유');
  await dialog.getByLabel('전체 이메일 주소 입력').fill(recipient.toUpperCase());
  await click(dialog, '검색');
  await expect(role).toHaveValue('view');
  await expect(dialog.getByRole('checkbox')).not.toBeChecked();
  await click(dialog, '공유하기');
  await expect(dialog.getByText('공유 중인 회원 1명')).toBeVisible();
  await expect(dialog.locator('.grant-row')).toContainText('보기 전용 · 다운로드 제한');

  step('수신자 보기와 다운로드·편집 차단');
  await shared.click();
  await click(guest, name);
  await expect(guest.getByRole('dialog').locator('pre')).toHaveText(original);
  await expect(editor).toHaveCount(0);
  expect(await status('download')).toBe(403);
  expect(await status('edit-content')).toBe(403);
  await guest.keyboard.press('Escape');
  await guest.getByRole('link', { name: '내 드라이브', exact: true }).click();

  step('같은 공유 화면에서 편집 권한으로 변경');
  await click(dialog, '변경');
  await role.selectOption('edit');
  await click(dialog, '저장');
  await expect(dialog.locator('.grant-row')).toContainText('편집');
  await expect(dialog.getByText('공유 설정을 저장했습니다.')).toBeVisible();
  await shared.click();
  await click(guest, name);
  await expect(editor).toHaveValue(original);

  step('같은 편집 회원의 두 탭에서 저장 전 원본 열기');
  const second = await guest.context().newPage();
  second.setDefaultTimeout(12000);
  await second.goto(guest.url());
  await click(second, name);
  const draft = second.getByRole('textbox', { name: '파일 내용' });
  await expect(draft).toHaveValue(original);

  step('수신자 저장과 소유자 미리보기 반영');
  await editor.fill(updated);
  await click(guest, '저장');
  await expect(guest.getByText('저장했습니다.', { exact: true })).toBeVisible();
  await owner.keyboard.press('Escape');
  await expect(owner.locator('aside pre')).toHaveText(updated);

  step('늦게 저장한 탭의 충돌 사본 안내와 두 회원의 독립된 본문 확인');
  const copy = '회의 기록 (충돌 사본).txt';
  const alternative = '회의는 저녁에 진행합니다.';
  await draft.fill(alternative);
  const [conflict] = await Promise.all([
    second.waitForResponse('**/drive/files/' + id + '/revisions'),
    click(second, '저장'),
  ]);
  expect(conflict.status()).toBe(201);
  await expect(second.getByRole('dialog').getByRole('status')).toContainText(
    '원본 폴더에 ‘' + copy + '’ 파일로 따로 저장했습니다.',
  );
  await second.close();

  async function verifyContents(file, content) {
    await click(owner, file);
    await expect(owner.locator('aside pre')).toHaveText(content);
    await click(guest, file);
    await expect(editor).toHaveValue(content);
  }

  await Promise.all([owner.reload(), guest.reload()]);
  await verifyContents(copy, alternative);
  // 이후 원본의 휴지통 이동·공유 회수 때 빈 목록을 확인하도록 사본 공유만 먼저 회수한다.
  await guest.keyboard.press('Escape');
  await revokeSelected();
  await owner.keyboard.press('Escape');
  await verifyContents(name, updated);

  step('회원 공유 파일을 휴지통에 옮긴 뒤 접근 차단과 복원 후 편집 재개');
  await editor.fill('휴지통 이동 후 저장 시도');
  await trashAndRestore(owner, name, expectAccessBlocked);
  await guest.reload();
  await click(guest, name);
  await expect(editor).toHaveValue(updated);
  expect(await status('download')).toBe(200);

  step('회수 후 열어 둔 편집기의 쓰기와 다시 읽기 차단');
  await editor.fill('회수 후 저장 시도');
  await revokeSelected();
  await expectAccessBlocked();
  await owner.keyboard.press('Escape');
  await expect(owner.locator('aside pre')).toHaveText(updated);
}
