import { watchFold } from './fold-reflow.mjs';
import { expect } from '@playwright/test';
import { readFileSync } from 'node:fs';

export async function media(page, address, step, reader, restrict) {
  const saved = () => expect(page.locator('output')).toHaveText('저장됨');
  const cards = page.locator('.doc-media');
  const shot = async (name) => {
    if (process.env.MEDIA_SHOTS)
      await page.screenshot({
        path: process.env.MEDIA_SHOTS + '/' + name + '.png',
        fullPage: true,
      });
  };
  let requests = 0;
  const track = (req) => {
    if (req.method() === 'GET' && /\/attachments\/[^/]+$/.test(req.url())) requests++;
  };
  page.on('request', track);
  await page.setViewportSize({ width: 1280, height: 1080 });
  await page.goto(address);
  await saved();
  async function insert(index, query, accept, fixture, name) {
    step(query + ' 슬래시 검색창 열기');
    const body = page.locator('.ProseMirror:visible').nth(index);
    await body.click();
    await expect(body).toBeFocused();
    await body.press('/');
    const search = page.getByRole('searchbox', { name: '블록 검색' });
    await expect(search).toBeFocused();
    step(query + ' 검색 결과와 첫 항목 선택');
    await page.keyboard.insertText(query);
    const first = page.getByRole('menuitem').first();
    await expect(first).toHaveAccessibleName(query);
    await expect(first).toHaveAttribute('data-active', 'true');
    step(query + ' 파일 선택창 열기');
    const [chooser] = await Promise.all([page.waitForEvent('filechooser'), search.press('Enter')]);
    step(query + ' 첨부 결과 확인');
    expect(await chooser.element().getAttribute('accept')).toBe(accept);
    const buffer = readFileSync('../crates/naru-http/tests/fixtures/' + fixture);
    await chooser.setFiles({ name, buffer, mimeType: 'application/octet-stream' });
    await expect(cards.nth(index)).toContainText(name);
    await saved();
  }
  await insert(0, '동영상', 'video/*', 'sunrise.webm', '바다의 아침.webm');
  await insert(1, '오디오', 'audio/*', 'notes.mp3', '시작 알림.mp3');
  step('첨부 후 문서 제목 저장');
  await page.getByRole('textbox', { name: '문서 제목' }).fill('아침을 여는 소리와 영상');
  await page.getByRole('button', { name: '제목 저장' }).click();
  await expect(page.getByRole('button', { name: '제목 저장' })).toHaveCount(0);

  const guest = await reader(track);
  const shared = guest.locator('.doc-media');
  await expect(shared).toHaveCount(2);
  await expect(shared.getByRole('button', { name: '미디어 설명 편집' })).toHaveCount(0);
  expect(requests).toBe(0);
  async function play(card) {
    await card.locator('.media-play').click();
    const player = card.locator('video,audio');
    await expect.poll(() => player.evaluate((v) => v.currentTime > 0 && !v.paused)).toBe(true);
    return player;
  }
  for (const [i, description] of [
    '잔잔한 물결 너머로 해가 떠오릅니다.',
    '음이 차례로 높아지는 짧은 알림음입니다.',
  ].entries()) {
    step((i ? '오디오' : '동영상') + ' 재생·일시 정지·탐색·설명 저장');
    const card = cards.nth(i);
    const player = await play(card);
    await player.evaluate((v) => {
      v.pause();
      v.currentTime = 3;
    });
    await expect.poll(() => player.evaluate((v) => !v.seeking && v.currentTime)).toBeCloseTo(3);
    await card.getByRole('button', { name: '미디어 설명 편집' }).click();
    await page.getByLabel('대체 설명').fill(description);
    await page.getByRole('button', { name: '미디어 설명 저장' }).click();
    await expect(shared.nth(i).locator('figcaption')).toHaveText(description);
    await expect(player).toHaveAccessibleDescription(description);
    expect(await player.evaluate((v) => v.currentTime)).toBeCloseTo(3);
  }
  expect(requests).toBe(2);
  await page.mouse.move(0, 0);
  await shot('desktop');
  const checkFold = await watchFold(page, 390);
  await page.setViewportSize({ width: 390, height: 844 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await checkFold();
  await shot('mobile');
  if (process.env.MEDIA_SHOTS)
    await page.screenshot({ path: process.env.MEDIA_SHOTS + '/fold.png' });

  step('정지 후 원본 해제·재열기');
  const video = cards.first().locator('video');
  await cards.first().locator('.media-play').click();
  await expect(video).toBeHidden();
  expect(await video.getAttribute('src')).toBeNull();
  await page.reload();
  await saved();
  await expect(cards.first().locator('figcaption')).toContainText('물결');
  expect(requests).toBe(2);

  step('불러오는 중 취소');
  const pattern = '**/attachments/*';
  let pending;
  await page.route(
    pattern,
    (route) => {
      pending = route;
    },
    { times: 1 },
  );
  const action = cards.first().locator('.media-play');
  await action.click();
  await expect.poll(() => Boolean(pending)).toBe(true);
  await expect(action).toHaveText('취소');
  await action.click();
  await pending.abort();
  await expect(action).toHaveText('재생');
  await expect(video).toBeHidden();

  step('손상 응답과 다시 시도');
  await page.route(
    pattern,
    (r) =>
      r.fulfill({
        status: 200,
        contentType: 'application/octet-stream',
        body: Buffer.alloc(readFileSync('../crates/naru-http/tests/fixtures/sunrise.webm').length),
      }),
    { times: 1 },
  );
  await cards.first().locator('.media-play').click();
  await expect(cards.first()).toContainText('재생할 수 없습니다');
  await play(cards.first());
  step('접근 거부 시 재시도와 다운로드 차단');
  await page.route(pattern, (r) => r.fulfill({ status: 404 }), { times: 1 });
  await cards.last().locator('.media-play').click();
  await expect(cards.last()).toContainText('공유 권한');
  await expect(cards.last().locator('.media-play')).toBeHidden();
  await expect(cards.last().locator('.image-download')).toBeHidden();

  step('재생 중 다운로드 금지 전환과 재진입 시 원본 요청 차단');
  const audio = await play(shared.last());
  const handle = await audio.elementHandle();
  const before = requests;
  await restrict();
  await expect(shared).toHaveCount(0, { timeout: 12000 });
  expect(await handle.evaluate((v) => v.paused && !v.hasAttribute('src'))).toBe(true);
  await guest.reload();
  await guest.waitForLoadState('networkidle');
  await expect(shared).toHaveCount(0);
  expect(requests).toBe(before);
}
