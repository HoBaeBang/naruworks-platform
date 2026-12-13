import { expect } from '@playwright/test';

// 복사 결과는 시험 페이지에서만 유지한다. 시스템 클립보드에 접근하지 않는다.
export function isolateClipboard() {
  let saved = '';
  Object.defineProperty(navigator, 'clipboard', {
    value: {
      writeText: async (text) => {
        saved = text;
      },
      readText: async () => saved,
    },
  });
}

export async function upload(owner, name, mimeType, buffer) {
  await owner.getByRole('button', { name: '업로드', exact: true }).click();
  const [response] = await Promise.all([
    owner.waitForResponse('**/drive/uploads/file'),
    owner.getByLabel('파일 선택').setInputFiles({ name, mimeType, buffer }),
  ]);
  expect(response.status()).toBe(201);
  await expect(owner.getByRole('dialog').getByText('파일 1개를 올렸습니다.')).toBeVisible();
  await owner.keyboard.press('Escape');
  return response.json();
}

export async function trashAndRestore(owner, name, checkBlocked) {
  const tabs = owner.locator('.drive-tabs');
  const columns = owner.locator('thead th:not(:has(.sr-only))');
  const button = (scope, name) => scope.getByRole('button', { name, exact: true });
  const dialog = owner.getByRole('dialog');
  const remove = '휴지통으로 이동';
  await expect(tabs.getByRole('link')).toHaveText(['내 드라이브', '공유받은 파일', '휴지통']);
  await expect(columns).toHaveText(['이름', '종류', '크기', '수정일', '공유 여부']);
  await expect(owner.getByRole('checkbox')).toHaveCount(0);

  let deletes = 0;
  const count = (r) => {
    if (r.method() === 'DELETE') deletes++;
  };
  owner.on('request', count);
  await button(owner, remove).click();
  await expect(dialog).toContainText(name);
  await button(dialog, '취소').click();
  await expect(dialog).toHaveCount(0);
  await expect(button(owner, name)).toBeVisible();
  expect(deletes).toBe(0);
  await button(owner, remove).click();
  const seoulDate = () => new Date().toLocaleDateString('ko-KR', { timeZone: 'Asia/Seoul' });
  const today = seoulDate();
  const [removed] = await Promise.all([
    owner.waitForResponse('**/drive/items/*'),
    button(dialog, remove).click(),
  ]);
  owner.off('request', count);
  expect(deletes).toBe(1);
  expect(removed.status()).toBe(204);
  await checkBlocked();

  await expect(button(owner, name)).toHaveCount(0);
  await tabs.getByRole('link', { name: '휴지통' }).click();
  await expect(columns).toHaveText(['이름', '종류', '크기', '자동 삭제까지', '원래 위치']);
  const row = owner.getByRole('row').filter({ hasText: name });
  // 삭제 직후 한국 시각 자정을 넘긴 경우에는 29일이 남는다.
  await expect(row.getByRole('cell').nth(3)).toHaveText(
    today === seoulDate() ? '30일 남음' : /^(29|30)일 남음$/,
  );
  await expect(row.getByRole('cell').nth(4)).toHaveText('/');
  await button(row, name + ' 복원').click();
  await expect(owner.getByText('휴지통이 비어 있습니다.')).toBeVisible();
  await owner.getByRole('status').getByRole('link', { name: '내 드라이브' }).click();
  await button(owner, name).click();
}
