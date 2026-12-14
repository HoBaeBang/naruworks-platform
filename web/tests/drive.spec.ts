import { test, expect, type Page } from '@playwright/test';
import { setup } from './session';

function folder(id: string, name: string, parentId: string | null = null) {
  return {
    id,
    name,
    kind: 'folder',
    parentId,
    sizeBytes: null,
    mimeType: null,
    updatedAt: '2026-12-14T02:00:00Z',
    shared: false,
    isLitpageDoc: false,
  };
}
function file(id: string, name: string, mimeType: string, sizeBytes: number, shared = false) {
  return { ...folder(id, name, 'p'), kind: 'file', mimeType, sizeBytes, shared };
}
async function drive(page: Page) {
  const auth = await setup(page);
  const folders = [
    folder('p', '프로젝트'),
    folder('a', '기획 자료', 'p'),
    folder('b', '디자인 자료', 'p'),
    folder('c', '회의록', 'p'),
  ];
  const files = [
    file('txt', '출시 계획.md', 'text/markdown', 49152, true),
    file('csv', '일정표.csv', 'text/csv', 126976),
    file('pdf', '브랜드 가이드.pdf', 'application/pdf', 4404019, true),
    file('img', '메인 시안.png', 'image/png', 2936012),
    file('zip', '자료 모음.zip', 'application/zip', 19293798),
  ];
  const state = {
    views: [] as string[],
    writes: [] as unknown[],
    fallback: false,
    fail: false,
    image:
      'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=',
  };
  await page.route('**/api/v1/drive/**', async (route) => {
    const request = route.request();
    const { searchParams: q, pathname } = new URL(request.url());
    const path = pathname.split('drive/')[1];
    const error = (status: number, code: string) => route.fulfill({ status, json: { code } });
    if (path === 'items') {
      if (state.fail) return error(503, 'UNAVAILABLE');
      const parent = q.get('parentId');
      const breadcrumbs = [];
      let current = folders.find((f) => f.id === parent);
      while (current) {
        breadcrumbs.unshift({ id: current.id, name: current.name });
        const next = current.parentId;
        current = folders.find((f) => f.id === next);
      }
      const items = [...folders, ...files].filter((f) => f.parentId === parent);
      const extra = q.get('cursor') === '1';
      return route.fulfill({
        json: {
          items: parent ? items : extra ? [folder('last', '추가 항목')] : items,
          breadcrumbs,
          nextCursor: !parent && !extra ? '1' : null,
        },
      });
    }
    if (path.startsWith('folders')) {
      if (request.headers()['x-csrf-token'] !== auth.csrf) return error(403, 'CSRF_REJECTED');
      const change = request.postDataJSON();
      state.writes.push(change);
      if (change.name === '기획 자료') return error(409, 'ITEM_NAME_CONFLICT');
      if (path === 'folders' && request.method() === 'POST') {
        const item = folder('new', change.name, change.parentId);
        folders.push(item);
        return route.fulfill({ status: 201, json: item });
      }
      const item = folders.find((f) => f.id === path.split('/')[1]);
      if (!item || request.method() !== 'PATCH') return error(404, 'FOLDER_NOT_FOUND');
      Object.assign(item, change);
      return route.fulfill({ json: item });
    }
    // 행에 마우스가 머무르면 상세 보기와 별개로 축소본을 요청한다.
    if (request.method() === 'GET' && /^files\/[^/]+\/thumbnail$/.test(path))
      return route.fulfill({ status: 204 });
    if (path.endsWith('/view')) {
      const id = path.split('/')[1];
      const n = Number(q.get('page'));
      state.views.push(id + '-' + n);
      if (id === 'img')
        return route.fulfill({
          json: {
            renderMode: 'image_preview',
            previewDataUrl:
              'data:image/webp;base64,UklGRiIAAABXRUJQVlA4IBYAAAAwAQCdASoBAAEADsD+JaQAA3AAAAAA',
            downloadAllowed: true,
          },
        });
      if (id === 'pdf' && n > 1) return error(422, 'PREVIEW_UNAVAILABLE');
      if (id === 'pdf')
        return route.fulfill({
          json: {
            renderMode: 'pdf_preview',
            previewDataUrl: state.image,
            downloadAllowed: false,
            page: n,
          },
        });
      if (id === 'txt')
        return route.fulfill({
          json: {
            renderMode: 'text_preview',
            previewText: '<b>업무</b>',
            truncated: true,
            downloadAllowed: true,
          },
        });
      return route.fulfill({ json: { renderMode: 'metadata_only', downloadAllowed: false } });
    }
    state.fallback = true;
    return error(404, 'UNEXPECTED');
  });
  return { state, auth };
}

test('목록과 경로, 폴더 생성·중복·이름 변경·루트 이동', async ({ page }) => {
  const { state, auth } = await drive(page);
  await page.goto('/');
  await page.getByRole('link', { name: '나루 드라이브' }).click();
  await page.getByText('더 보기').click();
  await expect(page.getByText('추가 항목')).toBeVisible();
  await page.getByRole('link', { name: '프로젝트' }).click();
  await expect(page).toHaveURL('/drive?folder=p');
  await page.getByRole('link', { name: '회의록' }).click();
  await expect(page.getByText('이 폴더는 비어 있습니다.')).toBeVisible();
  await page.getByRole('link', { name: '프로젝트' }).click();
  auth.csrf = crypto.randomUUID();
  await page.getByText('새 폴더').click();
  const input = page.getByRole('textbox');
  await input.fill('  ');
  await expect(page.getByText('만들기')).toBeDisabled();
  await input.fill('기획 자료');
  await page.getByText('만들기').click();
  await expect(page.getByRole('alert')).toContainText('같은 이름');
  await input.fill('  문서  ');
  await page.getByText('만들기').click();
  await page.getByRole('button', { name: '문서 상세 정보' }).click();
  await page.getByRole('button', { name: '이름 변경' }).click();
  await input.fill('결과물');
  await page.getByText('저장', { exact: true }).click();
  await page.getByRole('button', { name: '결과물 상세 정보' }).click();
  await page.getByRole('button', { name: '이동', exact: true }).click();
  const dialog = page.getByRole('dialog');
  await expect(dialog.getByRole('button', { name: '결과물' })).toBeDisabled();
  await dialog.getByText('내 드라이브').click();
  await dialog.getByText('여기로 이동').click();
  await expect(page.getByText('폴더를 이동했습니다.')).toBeVisible();
  await page.getByRole('navigation', { name: '폴더 경로' }).getByText('내 드라이브').click();
  await expect(page.getByText('결과물')).toBeVisible();
  expect(state.writes.slice(1)).toEqual([
    { name: '문서', parentId: 'p' },
    { name: '결과물' },
    { parentId: null },
  ]);
});

test('선택 파일만 화면용으로 열고 변환 실패 시 원본 요청 금지', async ({ page }) => {
  const { state } = await drive(page);
  await page.goto('/drive?folder=p');
  await expect(page.getByText('출시 계획.md')).toBeVisible();
  // 개발 모드 StrictMode의 중단 후 재요청을 제외하고 선택·쪽 전환 순서를 검증한다.
  expect(state.views.filter((value, i) => state.views[i - 1] !== value)).toEqual([]);
  await page.getByText('출시 계획.md').click();
  await expect(page.locator('pre')).toHaveText('<b>업무</b>');
  await expect(page.getByText('내용 일부만 표시합니다.')).toBeVisible();
  await page.getByText('브랜드 가이드.pdf').click();
  await expect(page.getByText('보기 전용 · 다운로드 제한')).toBeVisible();
  await page.getByLabel('다음 쪽').click();
  await expect(page.getByRole('alert')).toContainText('변환');
  await page.getByLabel('이전 쪽').click();
  await expect(page.locator('aside img')).toBeVisible();
  await page.getByText('메인 시안.png').click();
  await expect(page.locator('aside img')).toHaveAttribute('src', /^data:image\/webp/);
  await page.getByText('자료 모음.zip').click();
  await expect(page.getByText('미리보기가 제공되지 않습니다.')).toBeVisible();
  // 개발 모드 StrictMode의 중단 후 재요청을 제외하고 선택·쪽 전환 순서를 검증한다.
  expect(state.views.filter((value, i) => state.views[i - 1] !== value)).toEqual([
    'txt-1',
    'pdf-1',
    'pdf-2',
    'pdf-1',
    'img-1',
    'zip-1',
  ]);
  expect(state.fallback).toBe(false);
});

test('모바일 다크 영문에서 목록 재시도와 상세 시트', async ({ page }) => {
  const { state, auth } = await drive(page);
  auth.language = 'en';
  auth.theme = 'dark';
  state.fail = true;
  await page.setViewportSize({ width: 360, height: 760 });
  await page.goto('/drive?folder=p');
  await expect(page.getByRole('alert')).toContainText('Could not load');
  state.fail = false;
  await page.getByRole('button', { name: 'Retry' }).click();
  await page.getByText('출시 계획.md').click();
  await expect(page.getByRole('dialog')).toContainText('Only part');
  await page.keyboard.press('Escape');
  await expect(page.getByRole('dialog')).toHaveCount(0);
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(360);
});

test('세션이 바뀌면 폴더 쓰기와 목록 노출을 중단한다', async ({ page }) => {
  const { state } = await drive(page);
  await page.goto('/drive?folder=p');
  await page.getByText('새 폴더').click();
  await page.route('**/api/v1/auth/session', (route) =>
    route.fulfill({ status: 401, json: { code: 'AUTH_REQUIRED' } }),
  );
  await page.getByRole('textbox').fill('임시 폴더');
  await page.getByText('만들기').click();
  await expect(page.getByText('Google로 로그인')).toBeVisible();
  await expect(page.getByText('출시 계획.md')).toHaveCount(0);
  expect(state.writes).toHaveLength(0);
});

test('좁은 화면에서 상세를 열어 폴더를 수정한다', async ({ page }) => {
  await drive(page);
  await page.setViewportSize({ width: 380, height: 760 });
  await page.goto('/drive?folder=p');
  await page.getByRole('button', { name: '회의록 상세 정보' }).click();
  await page.getByRole('button', { name: '이름 변경' }).click();
  await page.getByRole('textbox').fill('주간 회의록');
  await page.getByRole('button', { name: '저장', exact: true }).click();
  await expect(page.getByRole('dialog')).toHaveCount(0);
  await expect(page.getByRole('link', { name: '주간 회의록' })).toBeVisible();
});
