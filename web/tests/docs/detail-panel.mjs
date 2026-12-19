import { expect } from '@playwright/test';

export async function detailPanel(page, table, step, shot) {
  const dialog = page.getByRole('dialog');
  const close = dialog.locator('.dialog-heading button');
  const more = page.locator('.doc-more');
  const comments = page.getByRole('button', { name: '댓글', exact: true });
  const share = page.locator('.doc-share');
  const size = (width, height) => page.setViewportSize({ width, height });
  const layout = async () => {
    await expect.poll(() => dialog.evaluate(el => {
      const box = el.getBoundingClientRect();
      const { height, offsetTop } = visualViewport;
      return el.matches(':modal') && el.clientWidth >= el.scrollWidth &&
        Math.abs(box.right - innerWidth) <= 1 && Math.abs(box.bottom - height - offsetTop) <= 1 &&
        (innerWidth < 840 ? box.x === 0 && box.height <= height * .9 + 1
          : box.x > 0 && Math.abs(box.height - height) <= 1);
    })).toBe(true);
    await expect(page.locator('.doc-mobile-nav')).toBeHidden();
    await expect(page.locator('.doc-input-bar')).toBeHidden();
    await expect(close).toBeInViewport();
    const box = await close.boundingBox();
    expect(Math.min(box.width, box.height)).toBeGreaterThanOrEqual(44);
  };
  step('댓글 작성 중 접기와 펼치기, 키보드 영역 축소와 숨은 도구로 복귀');
  await size(1280, 860);
  await comments.press('Enter');
  await expect(dialog).toHaveAccessibleName('댓글');
  await expect(close).toBeFocused();
  const text = dialog.getByLabel('댓글 작성');
  await text.fill('회의 자료도 함께 확인해 주세요.');
  for (const width of [840, 839, 738, 320, 416]) {
    await size(width, 657);
    await layout();
    await expect(text).toBeFocused();
    await expect(text).toHaveValue('회의 자료도 함께 확인해 주세요.');
  }
  await shot('comments');
  await page.evaluate(() => {
    Object.defineProperties(visualViewport, {
      height: { value: 315, configurable: true },
      offsetTop: { value: 24, configurable: true },
    });
    visualViewport.dispatchEvent(new Event('resize'));
  });
  await layout();
  await expect.poll(() => text.evaluate(el => el.getBoundingClientRect().bottom <= 339)).toBe(true);
  await page.evaluate(() => {
    delete visualViewport.height;
    delete visualViewport.offsetTop;
    visualViewport.dispatchEvent(new Event('resize'));
  });
  await page.keyboard.press('Escape');
  await expect(more).toBeFocused();
  await more.press('Space');
  await comments.press('Enter');
  await close.press('Enter');
  await expect(comments).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(more).toBeFocused();

  step('소유자 공유 창에 입력한 검색어와 Tab 초점, 닫기 후 복귀');
  await share.tap();
  await expect(dialog).toHaveAccessibleName('회원 공유');
  const search = dialog.locator('.grant-search input');
  await expect(search).toBeVisible();
  await close.press('Tab');
  await expect(search).toBeFocused();
  await search.fill('발표자');
  for (const width of [320, 816, 960]) {
    await size(width, 616);
    await layout();
    await expect(search).toBeFocused();
    await expect(search).toHaveValue('발표자');
  }
  await shot('share');
  await page.keyboard.press('Shift+Tab');
  await expect(close).toBeFocused();
  await close.tap();
  await expect(share).toBeFocused();

  step('속성 값 초안과 전체 표 전환 버튼, 요약에 남는 셀로 복귀');
  const value = table.getByRole('button', { name: '참석자 초대 · 예상 시간 · 2' });
  await value.press('Enter');
  await expect(dialog).toHaveAccessibleName('값 편집');
  const hours = dialog.getByLabel('예상 시간', { exact: true });
  await hours.fill('3');
  await size(360, 640);
  await layout();
  await expect(hours).toHaveValue('3');
  await expect(hours).toBeFocused();
  await shot('property');
  await page.keyboard.press('Escape');
  await expect(table.locator('.db-summary-toggle')).toBeFocused();
  const status = table.getByRole('button', { name: /^참석자 초대 · 상태 ·/ });
  await status.press('Enter');
  await layout();
  await size(1280, 860);
  await layout();
  await page.keyboard.press('Escape');
  await expect(status).toBeFocused();
}
