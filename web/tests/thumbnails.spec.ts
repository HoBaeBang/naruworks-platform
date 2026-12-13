import { test, expect, type Page } from '@playwright/test';
import { setup } from './session';

async function open(page: Page, shared = false) {
  const auth = await setup(page);
  if (shared) {
    auth.language = 'en';
    auth.theme = 'dark';
  }
  const items = [
    ['boat', '나루웍스 심벌.png', 'image/png', 'ready'],
    ['movie', '서비스 소개.mp4', 'video/mp4', 'pending'],
    ['pdf', '분기별 운영 계획.pdf', 'application/pdf', 'ready'],
    ['doc', '회의 기록', 'application/vnd.naruworks.document', 'unsupported'],
    ['zip', '지난 자료.zip', 'application/zip', 'unsupported'],
  ].map(([id, name, mimeType, thumbnailStatus], i) => ({
    id,
    fileId: id,
    name,
    mimeType,
    thumbnailStatus,
    kind: 'file',
    updatedAt: '2026-12-14T01:00:00Z',
    sizeBytes: 32768 * (i + 1),
    ownerName: '하늘',
    effectiveRole: 'view',
    downloadAllowed: false,
    documentId: id === 'doc' ? 'notes' : null,
  }));
  const state = { requests: [] as string[], denied: false, ready: false, webp: Buffer.alloc(0) };
  await page.route('**/api/v1/drive/**', async (route) => {
    const path = new URL(route.request().url()).pathname.split('/drive/')[1];
    if (path === 'items' || path === 'shared-with-me')
      return route.fulfill({ json: { items, breadcrumbs: [], nextCursor: null } });
    state.requests.push(path);
    if (state.denied) return route.fulfill({ status: 404 });
    if (path === 'files/movie/thumbnail' && !state.ready) return route.fulfill({ status: 204 });
    if (path === 'files/pdf/thumbnail') await new Promise((resolve) => setTimeout(resolve, 800));
    return route.fulfill({ contentType: 'image/webp', body: state.webp });
  });
  await page.goto(shared ? '/drive?tab=shared' : '/drive');
  await expect(page.locator('.item-name').first()).toBeVisible();
  state.webp = Buffer.from(
    await page.evaluate(async () => {
      const img = new Image();
      img.src = '/brand/paperboat.svg';
      await img.decode();
      const canvas = document.createElement('canvas');
      canvas.width = canvas.height = 192;
      canvas.getContext('2d')!.drawImage(img, 0, 0, 192, 192);
      return canvas.toDataURL('image/webp').split(',')[1];
    }),
    'base64',
  );
  return state;
}

test('내 드라이브에서 마우스가 머문 행만 요청하고 늦은 응답·형식 아이콘·이탈을 처리한다', async ({
  page,
}) => {
  const state = await open(page);
  const rows = page.locator('.item-name');
  const card = page.locator('.drive-thumbnail');
  expect(state.requests).toEqual([]);
  await rows.nth(1).hover();
  await rows.nth(2).hover();
  await expect.poll(() => state.requests).toEqual(['files/pdf/thumbnail']);
  await rows.first().hover();
  await expect(card.locator('img')).toHaveAttribute('alt', '나루웍스 심벌.png 썸네일');
  await page.waitForTimeout(850);
  await expect(card.locator('img')).toHaveJSProperty('naturalWidth', 192);
  await expect(card.locator('figcaption')).toHaveText('나루웍스 심벌.png');
  if (process.env.NW_THUMB_SHOTS)
    await page.screenshot({ path: process.env.NW_THUMB_SHOTS + '/drive.png' });
  await rows.nth(3).hover();
  await expect(card.locator('svg')).toBeVisible();
  await rows.nth(1).hover();
  await expect
    .poll(() => state.requests)
    .toEqual(['files/pdf/thumbnail', 'files/boat/thumbnail', 'files/movie/thumbnail']);
  await expect(card.locator('svg')).toBeVisible();
  state.ready = true;
  await expect(card.locator('img')).toHaveAttribute('alt', '서비스 소개.mp4 썸네일');
  await page.mouse.move(0, 0);
  await expect(card).toHaveCount(0);
});

test('공유받은 파일에서 다운로드 금지, 다크 테마와 공유 회수를 반영한다', async ({ page }) => {
  const state = await open(page, true);
  await page.locator('.item-name').first().hover();
  await expect(page.getByAltText('Thumbnail of 나루웍스 심벌.png')).toHaveJSProperty(
    'naturalWidth',
    192,
  );
  if (process.env.NW_THUMB_SHOTS)
    await page.screenshot({ path: process.env.NW_THUMB_SHOTS + '/shared.png' });
  state.denied = true;
  await expect(page.locator('.drive-thumbnail')).toHaveCount(0, { timeout: 8000 });
  expect(state.requests).toEqual(['files/boat/thumbnail', 'files/boat/thumbnail']);
});

test.describe('터치 환경', () => {
  test.use({ hasTouch: true, isMobile: true, viewport: { width: 375, height: 740 } });
  test('마우스 이벤트가 발생해도 호버 요청을 생략한다', async ({ page }) => {
    const state = await open(page);
    await page.locator('.item-name').first().hover();
    await page.waitForTimeout(500);
    expect(state.requests).toEqual([]);
    await expect(page.locator('.drive-thumbnail')).toHaveCount(0);
  });
});
