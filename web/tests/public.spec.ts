import { test, expect, type Page } from '@playwright/test';
import { randomBytes } from 'node:crypto';
import { setup } from './session';
import { isolateClipboard } from './drive-browser.mjs';
const file = {
  id: 'guide',
  kind: 'file',
  name: '프로젝트 킥오프 안내.txt',
  sizeBytes: 1852,
  mimeType: 'text/plain',
  updatedAt: '2026-12-13T01:00:00Z',
  shared: false,
};
const text =
  '첫 회의에서 함께 정할 내용\n\n이번 주에는 새 프로젝트의 목표와 일정을 정합니다. 각 팀에서 가장 중요하게 생각하는 점을 하나씩 가져와 주세요.\n\n1. 이번 달에 해결할 문제\n2. 팀별 역할과 첫 번째 작업\n3. 다음 회의까지 확인할 사항';
const token = () => randomBytes(32).toString('base64url');

async function owner(page: Page) {
  const auth = await setup(page);
  const blank = {
    exists: false,
    enabled: false,
    downloadAllowed: false,
    linkKey: null as string | null,
  };
  let link = { ...blank };
  await page.route('**/api/v1/drive/**', async (route) => {
    const req = route.request();
    const path = new URL(req.url()).pathname;
    if (path.endsWith('/items'))
      return route.fulfill({ json: { items: [file], breadcrumbs: [], nextCursor: null } });
    if (path.endsWith('/view'))
      return route.fulfill({
        json: { renderMode: 'text_preview', previewText: text, downloadAllowed: true },
      });
    if (!path.endsWith('/link')) return route.abort();
    if (req.method() === 'GET') return route.fulfill({ json: link });
    if (req.headers()['x-csrf-token'] !== auth.csrf)
      return route.fulfill({ status: 403, json: {} });
    if (req.method() === 'DELETE') {
      link = { ...blank };
      return route.fulfill({ status: 204 });
    }
    link = { ...req.postDataJSON(), exists: true, linkKey: link.linkKey ?? token() };
    return route.fulfill({ json: link });
  });
  await page.goto('/drive');
  await page.getByText(file.name, { exact: true }).click();
  await page.getByRole('button', { name: '공개 링크' }).click();
  await expect(page.getByRole('button', { name: '링크 만들기' })).toBeVisible();
  return () => link;
}

async function visitor(page: Page, key: string) {
  const state = {
    allowed: false,
    viewAllowed: true,
    pdf: false,
    status: 200,
    reads: [] as string[],
    leak: false,
  };
  await page.route('**/api/v1/**', (route) => {
    const req = route.request(),
      url = new URL(req.url());
    if (req.headers().referer?.includes(key) || req.headers().cookie || req.method() !== 'GET')
      state.leak = true;
    const root = '/api/v1/public/links/' + key;
    const suffix = url.pathname.startsWith(root) ? url.pathname.slice(root.length) : 'unexpected';
    state.reads.push(suffix);
    if (state.status !== 200)
      return route.fulfill({ status: state.status, json: { code: 'PUBLIC_LINK_UNAVAILABLE' } });
    if (suffix === '')
      return route.fulfill({ json: { ...file, viewOnly: true, downloadAllowed: state.allowed } });
    if (suffix === '/view') {
      const n = Number(url.searchParams.get('page'));
      if (n > 2) return route.fulfill({ status: 422, json: {} });
      return route.fulfill({
        json: {
          renderMode: state.pdf ? 'pdf_preview' : 'text_preview',
          previewText: text,
          downloadAllowed: state.viewAllowed,
          previewDataUrl: state.pdf
            ? 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jRZkAAAAASUVORK5CYII='
            : null,
        },
      });
    }
    return route.abort();
  });
  return state;
}

test('소유자가 주소를 복사하고 기존 링크를 끄거나 삭제한다', async ({ page }) => {
  await page.addInitScript(isolateClipboard);
  const current = await owner(page);
  await expect(page.getByRole('checkbox')).not.toBeChecked();
  await page.getByRole('button', { name: '링크 만들기' }).click();
  await page.getByRole('button', { name: '링크 복사' }).click();
  await expect(page.getByText('링크를 복사했습니다.')).toBeVisible();
  const key = current().linkKey;
  expect(
    await page.evaluate(
      async (k) => (await navigator.clipboard.readText()) === location.origin + '/share#' + k,
      key,
    ),
  ).toBe(true);
  await page.getByRole('checkbox').click();
  await expect(page.getByRole('checkbox')).toBeChecked();
  await expect.poll(() => current().downloadAllowed).toBe(true);
  await page.getByRole('button', { name: '링크 끄기' }).click();
  await expect(page.getByRole('textbox')).toHaveCount(0);
  await page.getByRole('button', { name: '링크 다시 켜기' }).click();
  await expect(page.getByRole('textbox')).toBeVisible();
  expect(current().linkKey === key).toBe(true);
  await page.getByRole('button', { name: '링크 삭제' }).click();
  await page.getByRole('button', { name: '링크 삭제' }).click();
  await expect(page.getByRole('button', { name: '링크 만들기' })).toBeVisible();
  expect(current().exists).toBe(false);
});
test('비로그인 화면은 원본과 세션을 요청하지 않으며 로그인 경로에 키를 전달하지 않는다', async ({
  page,
  context,
}) => {
  const key = token(),
    state = await visitor(page, key);
  await context.addCookies([{ name: 'sample', value: 'test', url: 'http://127.0.0.1:5292' }]);
  await page.goto('/share#' + key);
  await expect(page.getByText(/첫 회의에서/)).toBeVisible();
  await expect(page.getByRole('link', { name: '다운로드' })).toHaveCount(0);
  await expect(page.getByRole('textbox')).toHaveCount(0);
  expect(state.leak).toBe(false);
  expect([...new Set(state.reads)]).toEqual(['', '/view']);
  await page.getByRole('button', { name: 'EN' }).click();
  await expect(page.getByRole('link', { name: 'Sign in' })).toHaveAttribute('href', '/login');
  expect(
    await page
      .locator('header a')
      .evaluateAll((a) => a.every((x) => x.getAttribute('href') === '/login')),
  ).toBe(true);
});
test('PDF 쪽 이동과 마지막 쪽 복귀, 다운로드 이중 확인', async ({ page }) => {
  const key = token(),
    state = await visitor(page, key);
  state.pdf = true;
  state.allowed = true;
  state.viewAllowed = false;
  await page.goto('/share#' + key);
  await expect(page.getByText('1쪽')).toBeVisible();
  await expect(page.getByRole('link', { name: '다운로드' })).toHaveCount(0);
  state.viewAllowed = true;
  await page.getByRole('button', { name: '다음 쪽' }).click();
  await expect(page.getByText('2쪽')).toBeVisible();
  await expect(page.getByRole('link', { name: '다운로드' })).toBeVisible();
  await page.getByRole('button', { name: '다음 쪽' }).click();
  await page.getByRole('button', { name: '이전 쪽' }).click();
  await expect(page.getByText('2쪽')).toBeVisible();
  state.status = 404;
  await page.getByRole('button', { name: '이전 쪽' }).click();
  await expect(page.getByRole('alert')).toBeVisible();
  await expect(page.getByText(file.name)).toHaveCount(0);
});
test('잘못된 주소와 비활성·열람 불가 링크는 같은 안내만 표시한다', async ({ page }) => {
  const key = token(),
    state = await visitor(page, key);
  await page.goto('/share');
  const dialog = page.getByRole('alert');
  const expected = await dialog.textContent();
  expect(state.reads.length).toBe(0);
  for (const status of [403, 404, 410]) {
    state.status = status;
    await page.goto('/share#' + key);
    await expect(dialog).toHaveText(expected!);
    await page.goto('/share');
  }
});
