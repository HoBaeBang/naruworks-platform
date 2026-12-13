import { expect } from '@playwright/test';

export async function bookmarks(page, address, step, reader) {
  const button = (name) => page.getByRole('button', { name, exact: true });
  const saved = () => expect(page.locator('output')).toHaveText('저장됨', { timeout: 10000 });
  const shot = async (name) => {
    if (process.env.BOOKMARK_SHOTS)
      await page.screenshot({
        path: process.env.BOOKMARK_SHOTS + '/' + name + '.png',
        fullPage: name !== 'edit',
      });
  };
  const external = [];
  const track = (req) => {
    if (new URL(req.url()).hostname === 'example.org') external.push(req.url());
  };
  const card = page.locator('.doc-bookmark');
  const dialog = page.getByRole('dialog');
  const url = dialog.getByLabel('웹 주소');
  const title = dialog.getByLabel('북마크 제목');
  const save = button('북마크 저장');
  const link = card.getByRole('link');
  const target = 'https://example.org/design/review';
  step('웹 북마크 입력과 주소 검증');
  page.on('request', track);
  await page.setViewportSize({ width: 1280, height: 840 });
  await page.goto(address);
  await saved();
  await page.getByRole('textbox', { name: '문서 제목' }).fill('디자인 검토 자료');
  await button('제목 저장').click();
  await expect(button('제목 저장')).toHaveCount(0);
  await page
    .locator('.ProseMirror')
    .first()
    .fill('다음 회의 전까지 아래 안내에 따라 모바일 화면을 검토해 주세요.');
  await saved();
  await page.locator('.block-handle').first().click();
  await expect(page.getByRole('menuitem', { name: '웹 북마크' })).toBeDisabled();
  await page.getByRole('menuitem', { name: '아래에 추가' }).click();
  await saved();
  await page.locator('.ProseMirror').nth(1).focus();
  await page.keyboard.press('/');
  await page.getByRole('menuitem', { name: '웹 북마크' }).click();
  await url.fill('javascript:alert(1)');
  await save.click();
  await expect(dialog.getByRole('alert')).toContainText('주소');
  await url.fill(target);
  await save.click();
  await expect(link).toHaveAttribute('href', target);
  await expect(card.locator('bdi')).toHaveText('example.org');
  await expect(link).toHaveAttribute('rel', 'noopener noreferrer');
  await expect(link).toHaveAttribute('target', '_blank');
  await saved();
  step('제목 편집과 보기 전용 탭 동기화');
  const guest = await reader(track);
  const other = guest.locator('.doc-bookmark');
  await expect(other.getByRole('link')).toHaveAttribute('href', target);
  await expect(other.getByRole('button')).toHaveCount(0);
  const heading = '모바일 접근성 점검 안내';
  await button('북마크 편집').click();
  await title.fill(heading);
  await shot('edit');
  await save.click();
  await saved();
  await expect(other.locator('bdi')).toHaveText(heading);
  await expect(card.locator('bdi')).toHaveText(heading);
  await shot('desktop');
  step('주소만 변경하고 실행 취소와 다시 실행');
  await button('북마크 편집').click();
  await url.fill(target + '/mobile');
  await save.click();
  await expect(link).toHaveAttribute('href', target + '/mobile');
  await saved();
  await button('실행 취소').click();
  await expect(link).toHaveAttribute('href', target);
  await saved();
  await button('다시 실행').click();
  await expect(link).toHaveAttribute('href', target + '/mobile');
  await saved();
  await expect(other.getByRole('link')).toHaveAttribute('href', target + '/mobile');
  await guest.close();
  step('좁은 화면 재열기와 저장 충돌 시 초안 유지');
  await page.setViewportSize({ width: 390, height: 844 });
  await page.reload();
  await saved();
  await expect(link).toHaveAttribute('href', target + '/mobile');
  await expect(card.locator('bdi')).toHaveText(heading);
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await shot('mobile');
  await button('북마크 편집').click();
  await title.fill('수정 중인 제목');
  await page.route(
    '**/blocks',
    (r) => r.fulfill({ status: 409, json: { code: 'DOC_RESYNC_REQUIRED' } }),
    { times: 1 },
  );
  await save.click();
  await expect(dialog.getByRole('alert')).toContainText('저장하지 못했습니다');
  await expect(title).toHaveValue('수정 중인 제목');
  await button('취소').click();
  await expect(card.locator('bdi')).toHaveText(heading);
  await saved();
  expect(external).toHaveLength(0);
  page.off('request', track);
  await page.locator('.doc-block[data-kind=bookmark] .block-handle').click();
  await page.getByRole('menuitem', { name: '삭제', exact: true }).click();
  await expect(card).toHaveCount(0);
  await saved();
}
