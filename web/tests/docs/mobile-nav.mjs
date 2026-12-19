import { watchFold } from './fold-reflow.mjs';
import { expect } from '@playwright/test';

export async function mobileNavigation(page, step, shot) {
  const size = (width, height) => page.setViewportSize({ width, height });
  const afterLayout = () => page.evaluate(() =>
    new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  const button = name => page.getByRole('button', { name, exact: true });
  const nav = page.getByRole('navigation', { name: '문서 탐색' });
  const tree = page.getByRole('dialog', { name: '페이지 트리' });
  const inbox = page.getByRole('dialog', { name: '알림함' });
  const create = page.getByRole('dialog', { name: '새 문서' });
  const escape = () => page.keyboard.press('Escape');
  const title = page.getByLabel('문서 제목');
  const address = page.url();
  step('독립 탐색 폭에서만 하단 네 버튼과 푸터를 모두 사용');
  await page.reload();
  await expect(page.locator('output')).toHaveText('저장됨');
  for (const [width, height] of [[320, 640], [416, 657], [816, 616], [360, 840], [738, 819], [839, 520]]) {
    await size(width, height);
    await expect(nav).toBeVisible();
    const targets = nav.getByRole('button');
    await expect(targets).toHaveText(['문서', '검색', '알림', '새 문서']);
    for (const target of await targets.all()) {
      const box = await target.boundingBox();
      expect(box.width).toBeGreaterThanOrEqual(44);
      expect(box.height).toBeGreaterThanOrEqual(44);
      expect(box.y + box.height).toBeLessThanOrEqual(height);
    }
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);
    if (width === 360) await shot('nav-phone');
    if (width === 816) await shot('nav-fold');
    await page.evaluate(() => window.scrollTo(0, document.documentElement.scrollHeight));
    const footer = await page.locator('footer').boundingBox();
    step(width + 'px에서 푸터와 하단 탐색 분리');
    expect(footer.y + footer.height).toBeLessThanOrEqual((await nav.boundingBox()).y);
    await page.evaluate(() => window.scrollTo(0, 0));
  }
  step('창 크기가 바뀐 직후 직접 이동한 본문과 푸터를 이전 문단 위치로 되돌리지 않음');
  for (const target of [160, 'footer']) {
    await size(738, 819);
    await page.evaluate(() => window.scrollTo(0, document.documentElement.scrollHeight));
    await afterLayout();
    // 이전 문단을 기억한 상태에서 새 배치의 위치 보정보다 먼저 스크롤한다.
    await page.evaluate(target => {
      window.addEventListener('resize', () => {
        window.scrollTo(0, target === 'footer' ? document.documentElement.scrollHeight : target);
      }, { once: true });
    }, target);
    await size(839, 520);
    await afterLayout();
    if (target !== 'footer') expect(await page.evaluate(() => scrollY)).toBe(target);
  }
  const end = await page.locator('footer').boundingBox();
  expect(end.y + end.height).toBeLessThanOrEqual((await nav.boundingBox()).y);
  await shot('nav-footer');
  await page.evaluate(() => window.scrollTo(0, 0));
  for (const [wide, narrow] of [[840, 839], [960, 320], [1440, 416], [960, 738], [960, 816]]) {
    step(wide + 'px에서 ' + narrow + 'px로 접은 첫 배치와 하단 탐색');
    await size(wide, 840);
    await expect(nav).toHaveCount(0);
    const checkFold = await watchFold(page, narrow);
    await size(narrow, 840);
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(narrow);
    await checkFold();
    await expect(nav).toBeVisible();
  }
  step('트리와 제목 검색을 같은 창에서 열고 원래 버튼으로 복귀');
  await size(360, 840);
  await expect(nav).toBeVisible();
  // 회전 직후 본문 줄바꿈과 위치 보정이 끝난 다음 독자가 스크롤한 위치를 비교한다.
  await afterLayout();
  await page.evaluate(() => scrollTo(0, 160));
  const currentY = await page.evaluate(() => scrollY);
  expect(currentY).toBe(160);
  await button('문서').tap();
  await expect(tree).toBeVisible();
  const dialogY = await page.evaluate(() => scrollY);
  await expect(nav).toBeHidden();
  await escape();
  await expect(button('문서')).toBeFocused();
  step('탐색 전후 읽기 위치 유지 ' + [currentY, dialogY, await page.evaluate(() => scrollY)].join('/'));
  expect(dialogY).toBe(currentY);
  expect(await page.evaluate(() => scrollY)).toBe(currentY);
  await button('검색').press('Enter');
  const search = tree.getByRole('searchbox');
  await expect(search).toBeFocused();
  await expect(tree).toContainText('현재 문서의 하위 제목만');
  await page.keyboard.insertText('데이터');
  await expect(tree.locator('.page-matches')).toContainText('데이터베이스 활용');
  await size(816, 616);
  await expect(search).toBeFocused();
  await shot('nav-search');
  await escape();
  await expect(search).toHaveValue('');
  await escape();
  await expect(button('검색')).toBeFocused();
  step('트리를 거치지 않고 알림함 열기와 키보드 복귀');
  await button('알림').press('Space');
  await expect(inbox).toContainText('미확인 알림');
  await expect(tree).toHaveCount(0);
  await expect(nav).toBeHidden();
  await escape();
  await expect(button('알림')).toBeFocused();
  await button('알림').press('Enter');
  await expect(inbox).toBeVisible();
  await size(960, 616);
  await expect(page.locator('.doc-tree')).toBeVisible();
  await escape();
  await expect(button('페이지 트리')).toBeFocused();
  await size(360, 840);
  await page.evaluate(() => scrollTo(0, 0));
  step('입력·찾기·발표에서는 하단 탐색을 접고 제목 미저장 중에는 이동 차단');
  await page.keyboard.press('Control+f');
  await expect(page.getByLabel('찾을 내용')).toBeFocused();
  await expect(page.locator('.doc-input-bar')).toBeHidden();
  await expect(nav).toBeHidden();
  await escape();
  await button('문서 도구 더보기').press('Enter');
  await button('발표 시작').press('Enter');
  await expect(page.locator('.doc-stage')).toBeVisible();
  await expect(page.locator('.doc-input-bar')).toBeHidden();
  await expect(nav).toBeHidden();
  await escape();
  await escape();
  await expect(nav).toBeVisible();
  const line = page.locator('.doc-body .ProseMirror').first();
  await line.click();
  await expect(nav).toBeHidden();
  await page.keyboard.press('Home');
  await page.keyboard.press('Shift+ArrowRight');
  await expect(page.locator('.inline-tools')).toBeVisible();
  await expect(page.locator('.doc-input-bar')).toBeHidden();
  await expect(nav).toBeHidden();
  step('방향키로 선택을 해제한 뒤 본문을 떠나면 하단 탐색 복구');
  await page.keyboard.press('ArrowRight');
  await expect(page.locator('.inline-tools')).toHaveCount(0);
  await expect.poll(() => page.evaluate(() => window.getSelection().isCollapsed)).toBe(true);
  await line.blur();
  await expect(nav).toBeVisible();
  const oldTitle = await title.inputValue();
  await title.fill('저장 전 제목');
  await expect(nav).toBeHidden();
  await title.blur();
  await button('새 문서').tap();
  await expect(create).toHaveCount(0);
  await expect(page.locator('.doc-content [role=alert]')).toContainText('저장');
  await expect(page).toHaveURL(address);
  await expect(title).toHaveValue('저장 전 제목');
  await title.fill(oldTitle);
  await title.blur();
  step('새 문서 제목과 저장 위치 변경을 취소하면 원본 문서와 위치 유지');
  await button('새 문서').press('Enter');
  await expect(create.locator('input')).toBeFocused();
  await expect(page.locator('.doc-input-bar')).toBeHidden();
  await expect(create.locator('.doc-location')).toContainText('워크숍');
  await create.locator('input').fill('준비 목록');
  await create.locator('.doc-location').click();
  await expect(create.locator('.doc-folders')).toBeVisible();
  await create.getByRole('button', { name: '취소' }).click();
  await expect(create.locator('input')).toHaveValue('준비 목록');
  await shot('nav-create');
  await escape();
  await expect(button('새 문서')).toBeFocused();
  await expect(page).toHaveURL(address);
}

export async function mobileCreation(page, step) {
  step('모바일에서 보관할 폴더를 확인하고 새 문서 한 건 생성');
  await page.setViewportSize({ width: 416, height: 657 });
  await page.getByRole('button', { name: '새 문서', exact: true }).tap();
  const dialog = page.getByRole('dialog', { name: '새 문서' });
  const title = '워크숍 후속 회의';
  await dialog.locator('input').fill(title);
  await expect(dialog.locator('.doc-location')).toContainText('워크숍');
  await page.setViewportSize({ width: 960, height: 616 });
  await expect(dialog.locator('input')).toHaveValue(title);
  await page.setViewportSize({ width: 360, height: 840 });
  const created = page.waitForResponse(r => r.url().endsWith('/api/v1/docs/documents') && r.request().method() === 'POST');
  await dialog.getByRole('button', { name: '문서 만들기' }).tap();
  const response = await created;
  expect(response.ok()).toBe(true);
  await expect(page).toHaveURL(new RegExp('/docs/' + (await response.json()).documentId + '$'));
  await expect(page.getByLabel('문서 제목')).toHaveValue(title);
  await expect(page.locator('output')).toHaveText('저장됨');
  await expect(dialog).toHaveCount(0);
}
