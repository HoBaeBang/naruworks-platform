import { readFileSync } from 'node:fs';
import { chromium, expect } from '@playwright/test';
import { createServer } from 'vite';

const input = JSON.parse(readFileSync(0, 'utf8'));
const server = await createServer({
  logLevel: 'silent',
  cacheDir: 'node_modules/.vite-restore-version',
  envFile: false,
  server: {
    host: '127.0.0.1',
    port: 0,
    hmr: false,
    proxy: { '/api': { target: input.origin, ws: true, changeOrigin: false } },
  },
});
await server.listen();
const url = 'http://127.0.0.1:' + server.httpServer.address().port;
const browser = await chromium.launch();
const prior = '첫눈이 내리는 날 개막합니다.';
const later = '토요일 저녁에 개막합니다.';
const line = (page) => page.locator('.doc-body .ProseMirror').first();
async function open(cookie) {
  const context = await browser.newContext({ locale: 'ko-KR' });
  const [name, value] = cookie.split('=');
  await context.addCookies([{ name, value, url, httpOnly: true, sameSite: 'Lax' }]);
  const page = await context.newPage();
  page.setDefaultTimeout(12000);
  await page.goto(url + '/docs/' + input.doc);
  await expect(page.locator('output')).toHaveText('저장됨', { timeout: 12000 });
  return page;
}
let stage = '초기화';
try {
  const owner = await open(input.owner);
  const guest = await open(input.guest);
  const button = (name) => owner.getByRole('button', { name, exact: true });
  const panel = owner.getByRole('dialog');
  const versions = panel.locator('ol button');
  const review = button('문서 전체 복원 검토');
  const confirm = button('이 버전으로 문서 전체 복원');
  const shot = async (name) => {
    expect(await panel.evaluate((n) => n.scrollWidth <= n.clientWidth)).toBe(true);
    if (process.env.DOCS_VERSION_SHOTS)
      await owner.screenshot({ path: process.env.DOCS_VERSION_SHOTS + '/' + name + '.png' });
  };
  await owner.setViewportSize({ width: 1440, height: 1340 });
  stage = '공유 편집자와 미승인 제목 차단';
  await expect(guest.locator('.version-open')).toHaveCount(0);
  const title = owner.locator('form input[value="겨울 전시 기획안 최종"]');
  await title.fill('저장 전 제목');
  await button('버전 기록').press('Enter');
  await versions.last().press('Enter');
  await expect(panel.getByRole('article')).toContainText('저장·연결 상태');
  await expect(review).toHaveCount(0);
  await owner.keyboard.press('Escape');
  await owner.locator('form input[value="저장 전 제목"]').fill('겨울 전시 기획안 최종');
  stage = '전체 검토 취소와 키보드 초점';
  await button('버전 기록').press('Enter');
  await versions.last().press('Enter');
  await review.press('Enter');
  await expect(confirm).toBeVisible();
  await expect(panel).toContainText('블록 1개 복구 · 1개 삭제');
  await expect(panel).toContainText('☑ 전시장 예약');
  await expect(panel.locator('.version-styles').first()).toContainText('없음 → 숲');
  await expect(panel.locator('.version-styles').last()).toContainText('없음 → 별');
  await expect(panel.locator('.format-comparison strong')).toHaveText('첫눈이');
  await expect(panel.locator('.format-comparison em')).toHaveText('내리는');
  await expect(panel).toContainText('실행 취소 기록은 초기화');
  const tables = panel.locator('.version-table');
  await expect(tables).toHaveCount(2);
  await expect(tables.first().locator('td').last()).toHaveText('복도');
  await expect(tables.last().locator('caption')).toHaveText('일반 표 · 3행 3열');
  await expect(tables.last().locator('i')).toHaveText('빈 셀');
  await expect(tables.last().locator('th')).toHaveText(['작품', '위치', '비고']);
  await expect(tables.last().locator('td').last()).toHaveText('조명 확인');
  const moved = panel.locator('.version-block[data-moved="true"] .version-position');
  await expect(moved.first()).toContainText('순서 3 · 1단계');
  await expect(moved.last()).toContainText('순서 5 · 3단계 · 상위 4번');
  await expect(moved.last()).toContainText('위치 변경');
  const showTree = async () => {
    await tables.last().evaluate((node) => {
      node.scrollIntoView({ block: 'end' });
      node.closest('.version-detail').scrollBy(0, 64);
    });
    await expect(tables.last()).toBeInViewport();
  };
  await showTree();
  await shot('desktop');
  await button('미리보기로 돌아가기').press('Enter');
  await expect(review).toBeFocused();
  await review.press('Enter');
  await expect(confirm).toBeVisible();
  stage = '세션 확인 중 다른 기기 승인 시 전송 중단';
  let held;
  let sent = 0;
  owner.on('request', (request) => {
    if (request.method() === 'POST' && request.url().endsWith('/restore')) sent++;
  });
  await owner.route(
    '**/api/v1/auth/session',
    (route) => {
      held = route;
    },
    { times: 1 },
  );
  await confirm.press('Enter');
  await expect.poll(() => Boolean(held)).toBe(true);
  await line(guest).fill(later);
  await expect(line(owner)).toHaveText(later);
  await held.continue();
  await expect(confirm).toHaveCount(0);
  await expect(panel.getByRole('alert')).toBeVisible();
  expect(sent).toBe(0);
  await owner.keyboard.press('Escape');
  stage = '좁은 화면에서 최신 승인과 복원할 버전 대조';
  await owner.setViewportSize({ width: 390, height: 844 });
  await button('회원 메뉴').click();
  const change = owner.waitForResponse('**/api/v1/account/profile');
  await button('어둡게').click();
  expect((await change).ok()).toBe(true);
  await owner.keyboard.press('Escape');
  await button('문서 도구 더보기').press('Enter');
  await button('버전 기록').press('Enter');
  await expect(versions).toHaveCount(3, { timeout: 12000 });
  await versions.last().press('Enter');
  await review.press('Enter');
  await expect(confirm).toBeVisible();
  await expect(panel).toContainText(later);
  await showTree();
  await shot('mobile');
  stage = '복원 후 원격 동기화와 재열기';
  await confirm.press('Enter');
  await expect(panel.getByRole('status')).toContainText('승인 #3');
  await expect(line(owner)).toHaveText(prior);
  await expect(line(guest)).toHaveText(prior);
  await expect(guest.locator('.page-style')).toHaveAttribute('data-font', 'serif');
  await expect(guest.locator('.page-style [data-cover="forest"]')).toHaveCount(1);
  await button('버전 목록').press('Enter');
  await expect(versions).toHaveCount(4, { timeout: 12000 });
  await versions.first().press('Enter');
  await expect(panel.getByRole('article')).toContainText('참여 작가 소개');
  await owner.keyboard.press('Escape');
  await owner.reload();
  await expect(line(owner)).toHaveText(prior);
  await expect(owner.locator('form input[value="겨울 전시 기획안"]')).toHaveCount(1);
  await expect(owner.locator('.doc-body')).toContainText('참여 작가 소개');
  await expect(owner.locator('.doc-body')).not.toContainText('추가한 안내 문구');
  for (const page of [owner, guest]) {
    await expect(page.locator('.doc-block').nth(3)).toHaveAttribute('data-depth', '1');
    await expect(page.locator('.doc-block').nth(4)).toHaveAttribute('data-depth', '2');
    await expect(page.locator('.doc-table td')).toHaveText(['첫눈', '입구', '', '겨울 숲', '창가', '조명 확인']);
  }
  stage = '꾸미기만 바꾸고 직전 발행본으로 복원';
  await owner.setViewportSize({ width: 1440, height: 960 });
  await expect(owner.locator('.page-style')).toHaveAttribute('data-width', 'narrow');
  await button('페이지 꾸미기').click();
  await button('기본값으로').click();
  await button('저장').click();
  await expect(owner.locator('.page-style')).toHaveAttribute('data-width', 'normal');
  await button('버전 기록').press('Enter');
  await expect(versions).toHaveCount(5, { timeout: 12000 });
  await versions.nth(1).press('Enter');
  await review.press('Enter');
  await expect(panel.locator('.version-styles')).toContainText('기본 → 명조');
  await expect(panel).toContainText('블록 0개 복구 · 0개 삭제');
  await confirm.press('Enter');
  await expect(panel.getByRole('status')).toContainText('승인 #5');
  await expect(versions).toHaveCount(6, { timeout: 12000 });
  await owner.keyboard.press('Escape');
  await owner.reload();
  await expect(line(owner)).toHaveText(prior);
  await expect(owner.locator('.page-style')).toHaveAttribute('data-font', 'serif');
  await expect(owner.locator('.page-style [data-cover="forest"]')).toBeVisible();
  stage = '검토 중 소유권 회수 시 검토창 및 저장 동작 제거';
  await button('버전 기록').press('Enter');
  await expect(versions).toHaveCount(6);
  await versions.nth(1).press('Enter');
  await review.press('Enter');
  await expect(confirm).toBeVisible();
  await expect(tables).toHaveCount(2);
  const sentBefore = sent;
  process.stdout.write(Buffer.from([1]));
  await expect(panel).toHaveCount(0, { timeout: 15000 });
  await expect(owner.locator('.version-restore')).toHaveCount(0);
  expect(sent).toBe(sentBefore);
} catch {
  throw new Error('문서 전체 복원 시험 실패 · ' + stage);
} finally {
  await browser.close();
  await server.close();
}
