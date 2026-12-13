import { expect } from '@playwright/test';
import { readFileSync } from 'node:fs';

export async function images(page, address, step, reader) {
  const button = (name) => page.getByRole('button', { name, exact: true });
  const saved = () => expect(page.locator('output')).toHaveText('저장됨', { timeout: 10000 });
  const shot = async (name) => {
    if (process.env.IMAGE_SHOTS)
      await page.screenshot({
        path: process.env.IMAGE_SHOTS + '/' + name + '.png',
        fullPage: name !== 'edit',
      });
  };
  const figure = page.locator('.doc-image');
  const picture = figure.locator('img');
  const loaded = (img) =>
    expect.poll(() => img.evaluate((el) => el.naturalWidth), { timeout: 15000 }).toBeGreaterThan(0);
  const dialog = page.getByRole('dialog', { name: '이미지 설명 편집' });
  const requests = [];
  function track(request) {
    if (request.method() === 'GET' && /\/attachments\/[^/?]+$/.test(request.url()))
      requests.push(request.url());
  }
  page.on('request', track);
  step('실제 이미지 업로드와 원본 요청 없는 미리보기');
  await page.setViewportSize({ width: 1280, height: 900 });
  await page.goto(address);
  await saved();
  await page.getByRole('textbox', { name: '문서 제목' }).fill('캘린더 화면 검토');
  await button('제목 저장').click();
  await expect(button('제목 저장')).toHaveCount(0);
  await page
    .locator('.ProseMirror')
    .first()
    .fill('팀 일정을 한눈에 확인할 수 있도록 주간 보기를 첫 화면에 배치했습니다.');
  await saved();
  await page.locator('.block-handle').first().click();
  const picker = page.waitForEvent('filechooser');
  await page.getByRole('menuitem', { name: '파일 첨부' }).click();
  const name = '캘린더 시안.png';
  const buffer = readFileSync('../docs/assets/design-j/calendar-example.png');
  await (await picker).setFiles({ name, mimeType: 'image/png', buffer });
  await expect(figure).toBeVisible();
  await saved();
  await loaded(picture);
  expect(requests).toHaveLength(0);
  await expect(picture).toHaveAttribute('alt', '');
  step('캡션과 대체 텍스트 편집, 보기 전용 탭 반영');
  const guest = await reader(track);
  const other = guest.locator('.doc-image');
  await expect(other).toBeVisible();
  await expect(other.getByRole('button', { name: '이미지 설명 편집' })).toHaveCount(0);
  const caption = '캘린더 주간 보기 · 첫 화면 시안';
  const alt = '12월 14일부터 20일까지 시간대별 팀 일정을 표시한 주간 캘린더';
  await button('이미지 설명 편집').click();
  await dialog.getByLabel('캡션').fill(caption);
  await dialog.getByLabel('대체 텍스트').fill(alt);
  await shot('edit');
  await button('이미지 설명 저장').click();
  await expect(dialog).toHaveCount(0);
  await saved();
  await expect(other.locator('figcaption')).toHaveText(caption);
  await expect(other.getByRole('img', { name: alt })).toBeVisible();
  await guest.close();
  await page.evaluate(() => window.scrollTo(0, 0));
  await shot('desktop');
  step('이미지 설명 실행 취소와 다시 실행, 재열기');
  await button('실행 취소').click();
  await expect(picture).toHaveAttribute('alt', '');
  await button('다시 실행').click();
  await expect(picture).toHaveAttribute('alt', alt);
  await saved();
  await page.setViewportSize({ width: 390, height: 844 });
  await page.reload();
  await saved();
  await loaded(picture);
  await expect(figure.locator('figcaption')).toHaveText(caption);
  await expect(picture).toHaveAttribute('alt', alt);
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await shot('mobile');
  step('이미지 설명 충돌 시 초안 유지');
  await button('이미지 설명 편집').click();
  await dialog.getByLabel('캡션').fill('수정 중인 설명');
  await page.route(
    '**/blocks',
    (route) => route.fulfill({ status: 409, json: { code: 'DOC_RESYNC_REQUIRED' } }),
    { times: 1 },
  );
  await button('이미지 설명 저장').click();
  await expect(dialog.getByRole('alert')).toContainText('저장하지 못했습니다');
  await expect(dialog.getByLabel('캡션')).toHaveValue('수정 중인 설명');
  await button('취소').click();
  await expect(figure.locator('figcaption')).toHaveText(caption);
  step('변환 실패 시 원본 자동 요청 금지와 명시적 다운로드');
  await page.route('**/attachments/*/preview', (route) => route.fulfill({ status: 422 }), {
    times: 1,
  });
  await page.reload();
  await saved();
  await expect(figure.getByRole('status')).toBeVisible();
  expect(requests).toHaveLength(0);
  const [download] = await Promise.all([
    page.waitForEvent('download'),
    button(name + ' 다운로드').click(),
  ]);
  expect(download.suggestedFilename()).toBe(name);
  expect(readFileSync(await download.path()).equals(buffer)).toBe(true);
  expect(requests).toHaveLength(1);
  page.off('request', track);
  await page.locator('.doc-block[data-kind="attachment"] .block-handle').click();
  await page.getByRole('menuitem', { name: '삭제', exact: true }).click();
  await expect(figure).toHaveCount(0);
  await saved();
}
