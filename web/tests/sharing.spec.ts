import { expect, test, type Page } from '@playwright/test';
import { setup } from './session';

const file = {
  id: 'report',
  name: '서비스 출시 회의록.md',
  mimeType: 'text/markdown',
  kind: 'file',
  updatedAt: '2026-12-11T03:00:00Z',
  sizeBytes: 4531,
  isLitpageDoc: false,
  shared: true,
};
const person = { memberId: 'new', effectiveName: '이바다', email: '비공개' };
async function mock(page: Page) {
  const auth = await setup(page);
  const state = {
    requests: [] as string[],
    conflict: false,
    denied: false,
    base: '',
    content: '# 출시 회의\n\n주요 결정 사항과 다음 작업을 정리합니다.',
    writes: [] as unknown[],
  };
  let members = [
    { ...person, memberId: 'old', effectiveName: '김하늘', role: 'edit', downloadAllowed: true },
  ];
  await page.route('**/api/v1/drive/**', async (route) => {
    const req = route.request();
    const path = new URL(req.url()).pathname.split('/drive/')[1];
    state.requests.push(path);
    if (req.method() !== 'GET' && req.headers()['x-csrf-token'] !== auth.csrf)
      return route.fulfill({ status: 403, json: { code: 'CSRF_REJECTED' } });
    if (path === 'items')
      return route.fulfill({ json: { items: [file], nextCursor: null, breadcrumbs: [] } });
    if (path.endsWith('/shares')) return route.fulfill({ json: { items: members } });
    if (path.endsWith('/share-recipient-lookup')) return route.fulfill({ json: person });
    if (path.endsWith('/shares/new')) {
      members = members.filter((m) => m.memberId !== 'new');
      if (req.method() === 'PUT') {
        const body = req.postDataJSON();
        state.writes.push(body);
        members.push({ ...person, ...body });
      }
      return route.fulfill({ status: 204 });
    }
    if (path === 'shared-with-me')
      return route.fulfill({
        json: {
          items: [
            {
              ...file,
              fileId: 'report',
              effectiveRole: 'edit',
              canEdit: true,
              ownerName: '김하늘',
              downloadAllowed: true,
            },
            {
              ...file,
              fileId: 'view',
              name: '팀 운영 원칙.md',
              effectiveRole: 'view',
              canEdit: false,
              ownerName: '박여름',
              downloadAllowed: false,
            },
            {
              ...file,
              fileId: 'photo',
              name: '브랜드 가이드.pdf',
              mimeType: 'application/pdf',
              effectiveRole: 'view',
              canEdit: false,
              ownerName: '이바다',
              downloadAllowed: true,
            },
          ],
          nextCursor: null,
        },
      });
    if (path.endsWith('/view'))
      return route.fulfill({
        json: { renderMode: 'text_preview', previewText: '미리보기 전용', downloadAllowed: true },
      });
    if (path.endsWith('/edit-content'))
      return route.fulfill({
        json: { contentText: state.content, currentRevisionId: 'rev1', revisionNo: 1 },
      });
    if (path.endsWith('/revisions')) {
      if (state.denied) return route.fulfill({ status: 403, json: { code: 'EDIT_FORBIDDEN' } });
      state.base = req.postDataJSON().expectedRevisionId;
      state.content = req.postDataJSON().contentText;
      return route.fulfill({
        json: {
          outcome: state.conflict ? 'conflict_copy_created' : 'updated',
          file: { ...file, name: '회의록 (충돌 사본).md' },
          revisionId: 'rev2',
          revisionNo: 2,
        },
      });
    }
    return route.fulfill({ status: 404, json: {} });
  });
  return state;
}
test('공유 대상을 확인하고 보기·편집 변경과 회수 후에도 화면을 유지한다', async ({ page }) => {
  const state = await mock(page);
  await page.goto('/drive');
  await page.getByText(file.name, { exact: true }).click();
  await page.getByRole('button', { name: '회원 공유' }).click();
  const dialog = page.getByRole('dialog');
  await dialog.getByRole('textbox').fill(['test', 'example.invalid'].join('@'));
  await dialog.getByRole('button', { name: '검색' }).click();
  await expect(dialog.getByRole('combobox')).toHaveValue('view');
  await expect(dialog.getByRole('checkbox')).not.toBeChecked();
  await dialog.getByRole('button', { name: '공유하기' }).click();
  await expect(dialog.getByText('공유 중인 회원 2명')).toBeVisible();
  await dialog.getByRole('button', { name: '변경' }).last().click();
  await dialog.getByRole('combobox').selectOption('edit');
  await expect(dialog.getByRole('checkbox')).toBeDisabled();
  await dialog.getByRole('button', { name: '저장' }).click();
  await expect(dialog.getByText('공유 설정을 저장했습니다.')).toBeVisible();
  expect(state.writes).toEqual([
    { role: 'view', downloadAllowed: false },
    { role: 'edit', downloadAllowed: true },
  ]);
  await dialog.getByRole('button', { name: '변경' }).last().click();
  await dialog.getByRole('button', { name: '공유 취소' }).click();
  await dialog.getByRole('button', { name: '공유 취소' }).click();
  await expect(dialog.getByText('공유 중인 회원 1명')).toBeVisible();
});
test('좁은 화면에서 보기 권한은 미리보기만 요청하고 목록의 다운로드 제한을 유지한다', async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const state = await mock(page);
  await page.goto('/drive');
  await page.getByRole('link', { name: '공유받은 파일' }).click();
  await page.getByText('팀 운영 원칙.md').click();
  await expect(page.getByText('미리보기 전용')).toBeVisible();
  await expect(page.getByRole('link', { name: '다운로드' })).toHaveCount(0);
  expect(new Set(state.requests.filter((p) => p.startsWith('files/')))).toEqual(
    new Set(['files/view/view']),
  );
});
test('공유 미리보기 중 자동 조회로 회수를 반영하고 조회를 멈춘다', async ({ page }) => {
  await page.clock.install();
  await mock(page);
  const polls: string[] = [];
  await page.route('**/api/v1/drive/shared-with-me*', (route) => {
    const params = new URL(route.request().url()).searchParams;
    if (!params.has('poll')) return route.fallback();
    polls.push(params.get('poll') ?? '');
    return route.fulfill({ json: { items: [], nextCursor: null } });
  });
  await page.goto('/drive?tab=shared');
  await page.getByText('팀 운영 원칙.md').click();
  await expect(page.getByText('미리보기 전용')).toBeVisible();
  await page.clock.fastForward(31000);
  await expect(page.getByRole('dialog')).toHaveCount(0);
  await expect(page.getByText('미리보기 전용')).toHaveCount(0);
  await page.clock.fastForward(31000);
  expect(polls).toEqual(['true']);
});

test('저장 후 새 버전으로 다시 저장하며 충돌 사본을 안내한다', async ({ page }) => {
  const state = await mock(page);
  await page.goto('/drive?tab=shared');
  await page.getByText(file.name).click();
  const editor = page.getByRole('textbox');
  await expect(editor).toHaveValue(state.content);
  await editor.fill('첫 변경');
  await page.getByRole('button', { name: '저장', exact: true }).click();
  await expect(page.getByText('저장했습니다.', { exact: true })).toBeVisible();
  expect(state.base).toBe('rev1');
  state.conflict = true;
  await editor.fill('두 번째');
  await page.getByRole('button', { name: '저장', exact: true }).click();
  await expect(page.getByText(/충돌 사본/)).toBeVisible();
  expect(state.base).toBe('rev2');
  await expect(editor).toHaveCount(0);
});
test('미저장 편집을 닫기 전에 확인하고 권한이 회수되면 내용을 가린다', async ({ page }) => {
  const state = await mock(page);
  await page.goto('/drive?tab=shared');
  await page.getByText(file.name).click();
  await page.getByRole('textbox').fill('비공개 본문');
  await page.keyboard.press('Escape');
  await page.getByRole('button', { name: '취소', exact: true }).click();
  state.denied = true;
  await page.getByRole('button', { name: '저장', exact: true }).click();
  await expect(page.getByText(/편집 권한을 확인/)).toBeVisible();
  await expect(page.getByRole('textbox')).toHaveCount(0);
});
