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
