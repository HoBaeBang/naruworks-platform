import { test, expect, type Page } from '@playwright/test';
import { mkdtemp, writeFile, rm, mkdir, truncate } from 'node:fs/promises';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { setup } from './session';

const sample = {
  id: 'doc',
  parentId: null,
  name: '회의 자료.md',
  isLitpageDoc: false,
  kind: 'file',
  mimeType: 'text/markdown',
  sizeBytes: 14767,
  updatedAt: '2026-12-11T03:00:00Z',
  shared: true,
};
async function mock(page: Page) {
  const auth = await setup(page);
  const state = {
    deleted: false,
    allowed: true,
    transfers: [] as string[],
    mode: 'normal',
    folderBody: '',
    failedCsrf: false,
  };
  await page.route('**/api/v1/drive/**', async (route) => {
    const req = route.request();
    const path = new URL(req.url()).pathname.slice('/api/v1/drive/'.length);
    const method = req.method();
    if (method !== 'GET' && req.headers()['x-csrf-token'] !== auth.csrf) {
      state.failedCsrf = true;
      return route.fulfill({ status: 403, json: { code: 'CSRF_REJECTED' } });
    }
    if (path === 'items')
      return route.fulfill({
        json: { items: state.deleted ? [] : [sample], breadcrumbs: [], nextCursor: null },
      });
    if (path === 'files/doc/view')
      return route.fulfill({
        json: {
          renderMode: 'text_preview',
          previewText: '주간 회의 자료',
          truncated: false,
          downloadAllowed: state.allowed,
        },
      });
    if (path === 'files/doc/download')
      return route.fulfill({
        body: '자료',
        headers: { 'content-disposition': 'attachment; filename=sample.md' },
      });
    if (path === 'items/doc' && method === 'DELETE') {
      state.deleted = true;
      return route.fulfill({ status: 204 });
    }
    if (path === 'trash')
      return route.fulfill({
        json: {
          items: state.deleted
            ? [{ ...sample, originalPath: '/프로젝트/회의록', remainingCalendarDays: 23 }]
            : [],
          nextCursor: null,
        },
      });
    if (path === 'trash/doc/restore' && method === 'POST') {
      state.deleted = false;
      return route.fulfill({ json: sample });
    }
    if (path.startsWith('uploads/')) {
      state.transfers.push(method + ' ' + path);
      if (path === 'uploads/folder') {
        state.folderBody = req.postDataBuffer()!.toString();
        return route.fulfill({ json: { uploadedCount: 1, skipped: [] } });
      }
      if (path === 'uploads/file' && state.mode === 'singleCancel') return;
      if (path === 'uploads/file' && state.mode === 'serverLimit')
        return route.fulfill({ status: 413, json: { code: 'FILE_TOO_LARGE' } });
      if (path.endsWith('/complete') && state.mode === 'lateCancel') return;
      if (method === 'DELETE' && state.mode === 'lateCancel')
        return route.fulfill({ status: 409, json: { code: 'UPLOAD_SESSION_CLOSED' } });
      if (path.endsWith('/complete') && state.mode === 'incomplete')
        return route.fulfill({ status: 422, json: { code: 'UPLOAD_SIZE_MISMATCH' } });
      if (path === 'uploads/file' && state.mode !== 'normal')
        return route.fulfill({ status: 413, body: 'too large' });
      if (path === 'uploads/sessions') return route.fulfill({ json: { uploadId: 'id' } });
      if (path.endsWith('parts/1') && state.mode === 'cancel') return;
      return route.fulfill({ json: sample });
    }
    return route.fulfill({ status: 404 });
  });
  return state;
}
async function openUpload(page: Page) {
  await page.goto('/drive');
  await page.getByRole('button', { name: '업로드', exact: true }).click();
}
const input = { name: '원고.txt', mimeType: 'text/plain', buffer: Buffer.from('원고') };

test('빈 파일은 전송하지 않고 다시 고른 파일을 한 번 전송한다', async ({ page }) => {
  const state = await mock(page);
  await openUpload(page);
  const picker = page.getByLabel('파일 선택');
  await picker.setInputFiles({ ...input, buffer: Buffer.alloc(0) });
  await expect(page.getByText('빈 파일은 올릴 수 없습니다.')).toBeVisible();
  expect(state.transfers).toHaveLength(0);
  await picker.setInputFiles(input);
  await expect(page.getByText('파일 1개를 올렸습니다.')).toBeVisible();
  expect(state.transfers).toEqual(['POST uploads/file']);
  expect(state.failedCsrf).toBe(false);
});

for (const allSkipped of [false, true]) {
  test(`폴더 내 빈 파일·1 GiB 초과 경로와 사유 안내, ${allSkipped ? '전부 제외' : '1 B 전송'}`, async ({
    page,
  }) => {
    const state = await mock(page);
    const dir = await mkdtemp(join(tmpdir(), 'drive-'));
    try {
      const sub = join(dir, '업무');
      await mkdir(sub);
      await writeFile(join(sub, '공백.txt'), '');
      await writeFile(join(sub, '초과.bin'), '');
      await truncate(join(sub, '초과.bin'), 1024 ** 3 + 1);
      if (!allSkipped) await writeFile(join(sub, '메모.txt'), 'x');
      await openUpload(page);
      await page.getByLabel('폴더 선택').setInputFiles(dir);
      const excluded = page.getByRole('dialog').getByRole('listitem');
      await expect(excluded).toHaveCount(2);
      await expect(excluded.filter({ hasText: '/업무/공백.txt' })).toContainText(
        '빈 파일은 올릴 수 없습니다.',
      );
      await expect(excluded.filter({ hasText: '/업무/초과.bin' })).toContainText(
        '1 GiB를 초과했습니다.',
      );
      if (allSkipped) {
        await expect(
          page.getByText('올릴 수 있는 파일이 없습니다. 다시 선택해 주세요.'),
        ).toBeVisible();
        expect(state.transfers).toEqual([]);
        await page.getByLabel('파일 선택').setInputFiles(input);
        await expect(excluded).toHaveCount(0);
        await expect.poll(() => state.transfers).toEqual(['POST uploads/file']);
      } else {
        expect(state.transfers).toEqual(['POST uploads/folder']);
        expect(state.folderBody).toContain('name="relativePath"');
        expect(state.folderBody).toContain('/업무/메모.txt');
        expect(state.folderBody).not.toMatch(/공백.txt|초과.bin/);
      }
      await expect(page.getByText('파일 1개를 올렸습니다.')).toBeVisible();
      expect(state.failedCsrf).toBe(false);
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  });
}

test('프록시 413 후 분할 전송을 확정한다', async ({ page }) => {
  const state = await mock(page);
  state.mode = 'split';
  await openUpload(page);
  await page.getByLabel('파일 선택').setInputFiles(input);
  await expect(page.getByText('파일 1개를 올렸습니다.')).toBeVisible();
  expect(state.transfers).toEqual([
    'POST uploads/file',
    'POST uploads/sessions',
    'PUT uploads/sessions/id/parts/1',
    'POST uploads/sessions/id/complete',
  ]);
});

for (const split of [false, true]) {
  test(`${split ? '분할' : '단일'} 전송 중 진행률 없이 취소한 뒤 처음부터 다시 선택한다`, async ({
    page,
  }) => {
    const state = await mock(page);
    state.mode = split ? 'cancel' : 'singleCancel';
    await openUpload(page);
    const picker = page.getByLabel('파일 선택');
    await picker.setInputFiles(input);
    await expect.poll(() => state.transfers.at(-1)).toContain(split ? 'parts/1' : 'uploads/file');
    const dialog = page.getByRole('dialog');
    await expect(dialog.getByRole('status')).toHaveText('업로드 중');
    await expect(dialog.getByRole('progressbar')).toHaveCount(0);
    await expect(dialog).not.toContainText('%');
    await dialog.getByRole('button', { name: '취소' }).click();
    await expect(dialog.getByRole('alert')).toContainText('취소했습니다');
    if (split) expect(state.transfers.at(-1)).toBe('DELETE uploads/sessions/id');
    else expect(state.transfers).toEqual(['POST uploads/file']);
    expect(state.transfers.join()).not.toContain('complete');
    state.mode = 'normal';
    await picker.setInputFiles(input);
    await expect(dialog.getByRole('status')).toHaveText('파일 1개를 올렸습니다.');
    expect(state.transfers.at(-1)).toBe('POST uploads/file');
    expect(state.failedCsrf).toBe(false);
  });
}

test('취소보다 먼저 확정된 파일은 완료로 표시한다', async ({ page }) => {
  const state = await mock(page);
  state.mode = 'lateCancel';
  await openUpload(page);
  await page.getByLabel('파일 선택').setInputFiles(input);
  await expect.poll(() => state.transfers.at(-1)).toContain('/complete');
  await page.getByRole('button', { name: '취소' }).click();
  await expect(page.getByText('파일 1개를 올렸습니다.')).toBeVisible();
  expect(state.transfers.at(-1)).toBe('DELETE uploads/sessions/id');
});

test('서버의 파일 크기 거부는 분할로 우회하지 않는다', async ({ page }) => {
  const state = await mock(page);
  state.mode = 'serverLimit';
  await openUpload(page);
  await page.getByLabel('파일 선택').setInputFiles(input);
  await expect(page.getByRole('alert')).toContainText('1 GiB를 초과했습니다.');
  expect(state.transfers).toEqual(['POST uploads/file']);
});

test('분할 확정 실패 시 파트를 정리하고 다시 선택한 파일만 처음부터 전송한다', async ({ page }) => {
  const state = await mock(page);
  state.mode = 'incomplete';
  await openUpload(page);
  const picker = page.getByLabel('파일 선택');
  await picker.setInputFiles(input);
  await expect(page.getByRole('alert')).toContainText(
    '파일이 온전히 전송되지 않았습니다. 다시 선택해 주세요.',
  );
  expect(state.transfers.at(-1)).toBe('DELETE uploads/sessions/id');
  state.mode = 'normal';
  await picker.setInputFiles(input);
  await expect(page.getByText('파일 1개를 올렸습니다.')).toBeVisible();
  expect(state.transfers.at(-1)).toBe('POST uploads/file');
  expect(state.failedCsrf).toBe(false);
});

test('원본 다운로드 허용 여부에 따라 링크를 제한한다', async ({ page }) => {
  const state = await mock(page);
  await page.goto('/drive');
  await page.getByText(sample.name).click();
  const pending = page.waitForEvent('download');
  await page.getByRole('link', { name: '다운로드' }).click();
  expect((await pending).suggestedFilename()).toBe('sample.md');
  state.allowed = false;
  await page.reload();
  await page.getByText(sample.name).click();
  await expect(page.getByText('보기 전용 · 다운로드 제한')).toBeVisible();
  await expect(page.getByRole('link', { name: '다운로드' })).toHaveCount(0);
});

test('삭제 확인과 취소, 휴지통 남은 일수와 원래 위치, 루트 복원', async ({ page }) => {
  const state = await mock(page);
  await page.goto('/drive');
  await page.getByText(sample.name).click();
  await page.getByRole('button', { name: '휴지통으로 이동' }).click();
  await page.getByRole('button', { name: '취소' }).click();
  expect(state.deleted).toBe(false);
  await page.getByRole('button', { name: '휴지통으로 이동' }).click();
  await page.getByRole('dialog').getByRole('button', { name: '휴지통으로 이동' }).click();
  await expect(page.getByText('드라이브가 비어 있습니다.')).toBeVisible();
  await page.getByRole('link', { name: '휴지통' }).click();
  await expect(page.getByRole('cell', { name: '23일 남음', exact: true })).toBeVisible();
  await expect(page.getByRole('cell', { name: '/프로젝트/회의록', exact: true })).toBeVisible();
  await expect(page.getByText('수정일')).toHaveCount(0);
  await page.getByRole('button', { name: /회의 자료.md 복원/ }).click();
  await expect(page.getByText('휴지통이 비어 있습니다.')).toBeVisible();
  await page.getByRole('status').getByRole('link').click();
  await expect(page.getByText(sample.name)).toBeVisible();
});
