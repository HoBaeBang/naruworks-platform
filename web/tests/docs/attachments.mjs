import { expect } from '@playwright/test';
import { readFile } from 'node:fs/promises';

export async function attachments(page, url, step) {
  const saved = () => expect(page.locator('output')).toHaveText('저장됨', { timeout: 10000 });
  const button = (name) => page.getByRole('button', { name, exact: true });
  const first = page.locator('.ProseMirror').first();
  const cards = page.locator('.doc-attachment');
  const shot = async (name) => {
    if (process.env.ATTACHMENT_SHOTS)
      await page.screenshot({
        path: process.env.ATTACHMENT_SHOTS + '/' + name + '.png',
        fullPage: true,
      });
  };
  const drop = (name, content) =>
    first.evaluate(
      (el, { name, content }) => {
        const data = new DataTransfer();
        data.items.add(new File([content], name, { type: 'text/plain' }));
        for (const type of ['dragover', 'drop']) {
          if (
            el.dispatchEvent(
              new DragEvent(type, { dataTransfer: data, bubbles: true, cancelable: true }),
            )
          )
            throw new Error('파일 드롭 미처리');
        }
      },
      { name, content },
    );
  step('파일 드롭과 다른 탭의 첨부 블록');
  await page.setViewportSize({ width: 1280, height: 810 });
  await page.goto(url + '/docs');
  await page.getByRole('textbox', { name: '문서 제목' }).fill('겨울 워크숍 안내');
  await button('문서 만들기').click();
  await saved();
  await first.fill('팀별 일정을 확인하고 준비물 목록을 내려받아 주세요.');
  await saved();
  const other = await page.context().newPage();
  await other.goto(page.url());
  await expect(other.locator('output')).toHaveText('저장됨');
  await drop('빈 파일.txt', '');
  await expect(page.locator('.attachment-status')).toContainText('빈 파일');
  await expect(cards).toHaveCount(0);
  const data = '10시 집합, 11시 팀별 워크숍';
  const name = '워크숍 일정.txt';
  await drop(name, data);
  await expect(cards).toHaveCount(1);
  await saved();
  await expect(other.locator('.doc-attachment')).toContainText(name);
  await other.close();
  await expect(first).toHaveText('팀별 일정을 확인하고 준비물 목록을 내려받아 주세요.');
  await button('실행 취소').click();
  await saved();
  await expect(cards).toHaveCount(0);
  await button('다시 실행').click();
  await saved();
  await expect(cards).toHaveCount(1);
  step('메뉴에서 파일 첨부와 재열기');
  await page.locator('.block-handle').last().click();
  const picker = page.waitForEvent('filechooser');
  await page.getByRole('menuitem', { name: '파일 첨부' }).click();
  await (
    await picker
  ).setFiles({
    name: '팀별 준비물 목록.csv',
    mimeType: 'text/csv',
    buffer: Buffer.from('팀,준비물\n디자인,스케치북\n개발,노트북'),
  });
  await expect(cards).toHaveCount(2);
  await saved();
  await page.reload();
  await saved();
  await expect(cards.nth(1)).toContainText('팀별 준비물 목록.csv');
  await shot('desktop');
  await page.setViewportSize({ width: 390, height: 844 });
  await shot('mobile');
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  step('첨부 원본 다운로드');
  const download = page.waitForEvent('download');
  await cards.first().click();
  const file = await download;
  expect(file.suggestedFilename()).toBe(name);
  expect(await readFile(await file.path(), 'utf8')).toBe(data);
  step('전송 취소와 원문 보존');
  let held;
  await page.route(
    '**/attachments?*',
    (route) => {
      held = route;
    },
    { times: 1 },
  );
  await drop('취소.txt', '취소할 내용');
  await expect.poll(() => !!held).toBe(true);
  await button('업로드 취소').click();
  await expect(page.locator('.attachment-status')).toContainText('전송을 중단');
  await held.abort();
  await saved();
  await expect(cards).toHaveCount(2);
  step('첨부 충돌 안내와 편집 재개');
  await page.route(
    '**/attachments?*',
    (route) => route.fulfill({ status: 409, json: { code: 'DOC_RESYNC_REQUIRED' } }),
    { times: 1 },
  );
  await drop('동시 변경.txt', '다른 내용');
  await expect(page.locator('.attachment-status')).toContainText('문서가 변경');
  await saved();
  await expect(cards).toHaveCount(2);
  await first.fill('변경 후 편집 가능');
  await saved();
  await page.reload();
  await expect(first).toHaveText('변경 후 편집 가능');
}
