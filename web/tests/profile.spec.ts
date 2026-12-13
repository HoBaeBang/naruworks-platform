import { test, expect, type Page } from '@playwright/test';
import { setup } from './session';
async function prepare(page: Page) {
  const api = await setup(page);
  const record = {
    googleName: '김하늘',
    googleEmail: '비공개',
    photoUrl: null,
    displayName: null as string | null,
    driveUsedBytes: 326421112,
    theme: 'light',
    language: 'ko',
  };
  const writes: string[] = [];
  await page.route('**/api/v1/account**', (route) => {
    const req = route.request();
    if (req.method() === 'GET') return route.fulfill({ json: record });
    if (req.headers()['x-csrf-token'] !== api.csrf) return route.fulfill({ status: 403, json: {} });
    writes.push(req.method());
    if (req.method() === 'DELETE') {
      api.signedIn = false;
      return route.fulfill({ status: 204 });
    }
    const patch = req.postDataJSON();
    if (patch.displayName === '예약')
      return route.fulfill({ status: 409, json: { code: 'DISPLAY_NAME_TAKEN' } });
    Object.assign(record, patch);
    api.theme = record.theme;
    api.language = record.language;
    return route.fulfill({ json: record });
  });
  return { writes, api, record };
}
test('프로필에서 Google 정보·사용량과 표시 이름 규칙, 중복·예약 상태를 확인한다', async ({
  page,
}) => {
  const { writes } = await prepare(page);
  await page.goto('/');
  await page.getByRole('button', { name: '회원 메뉴' }).click();
  await expect(page.getByText('회원 탈퇴')).toHaveCount(0);
  await page.getByRole('link', { name: '프로필' }).click();
  await expect(page.getByText('김하늘', { exact: true })).toBeVisible();
  await expect(page.getByText(/MB/)).toBeVisible();
  const field = page.getByLabel('표시 이름');
  const save = page.getByRole('button', { name: '저장', exact: true });
  for (const name of ['a', '하 늘', '가나다라마바사아자차카', '하늘!']) {
    await field.fill(name);
    await expect(save).toBeDisabled();
  }
  expect(writes).toHaveLength(0);
  await field.fill('예약');
  await save.click();
  await expect(page.getByRole('alert')).toContainText('이미 사용');
  await field.fill('가나다라마바사아자차');
  await save.click();
  await expect(page.getByText('변경 사항을 저장했습니다.')).toBeVisible();
  await page.reload();
  await expect(field).toHaveValue('가나다라마바사아자차');
  await field.fill('');
  await expect(save).toBeDisabled();
});
test('언어와 테마를 저장하고 다시 열면 계정 설정이 적용된다', async ({ page }) => {
  await prepare(page);
  await page.goto('/profile');
  await page.getByRole('button', { name: 'English' }).click();
  await page.getByRole('button', { name: '어둡게' }).click();
  await page.getByRole('button', { name: '저장', exact: true }).click();
  await expect(page.getByText('Changes saved.')).toBeVisible();
  await page.reload();
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
  await expect(page.getByRole('heading', { name: 'Profile' })).toBeVisible();
});
test('좁은 화면의 탈퇴 확인에서 취소·확정 후 로그인과 복구 안내를 확인한다', async ({ page }) => {
  const { writes, api } = await prepare(page);
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/profile');
  await page.getByRole('link', { name: '계정 설정' }).click();
  await page.getByRole('button', { name: '회원 탈퇴' }).click();
  await expect(page.getByRole('dialog')).toContainText('30일');
  await page.getByRole('button', { name: '취소' }).click();
  expect(writes).toHaveLength(0);
  await page.getByRole('button', { name: '회원 탈퇴' }).click();
  await page.getByRole('button', { name: '탈퇴 확정' }).click();
  await expect(page.getByText('회원 탈퇴가 완료되었습니다.')).toBeVisible();
  expect(writes).toEqual(['DELETE']);
  api.restored = true;
  api.signedIn = true;
  await page.goto('/');
  await expect(page.getByRole('dialog')).toBeVisible();
});
