import { expect } from '@playwright/test';

const button = (scope, name) => scope.getByRole('button', { name, exact: true });
const radio = (scope, name) => scope.getByRole('radio', { name, exact: true });
const shot = async (scope, name) => {
  if (process.env.DOCS_STYLE_SHOTS)
    await scope.screenshot({ path: process.env.DOCS_STYLE_SHOTS + '/' + name + '.png' });
};

async function checkControls(dialog) {
  const measures = await dialog.evaluate((node) => {
    const luminance = (color) => {
      const values = color
        .match(/\d+/g)
        .slice(0, 3)
        .map((n) => Number(n) / 255)
        .map((v) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
      return values[0] * 0.2126 + values[1] * 0.7152 + values[2] * 0.0722;
    };
    return Array.from(
      node.querySelectorAll('.page-design label, .style-actions .primary'),
      (item) => {
        const { color, backgroundColor } = getComputedStyle(item);
        const a = luminance(color);
        const b = luminance(backgroundColor);
        return [
          Math.min(item.offsetWidth, item.offsetHeight),
          (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05),
        ];
      },
    );
  });
  expect(measures).toHaveLength(17);
  for (const [size, ratio] of measures) {
    expect(size).toBeGreaterThanOrEqual(44);
    expect(ratio).toBeGreaterThanOrEqual(4.5);
  }
  expect(await dialog.evaluate((node) => node.scrollWidth <= node.clientWidth)).toBe(true);
}

export async function pageStyle(page, guest, other, step) {
  const dialog = page.getByRole('dialog', { name: '페이지 꾸미기' });
  const open = button(page, '페이지 꾸미기');
  const body = page.locator('.doc-body');
  const header = (tab) => tab.locator('.page-style');
  const external = [];
  const watch = (request) => {
    if (!['127.0.0.1', 'localhost'].includes(new URL(request.url()).hostname))
      external.push(request.resourceType());
  };
  page.on('request', watch);
  step('꾸미기 선택 취소와 키보드 초점 복원');
  await expect(button(guest, '페이지 꾸미기')).toHaveCount(0);
  await open.press('Enter');
  await radio(dialog, '책').check();
  await page.keyboard.press('Escape');
  await expect(open).toBeFocused();
  await open.press('Enter');
  await expect(radio(dialog, '책')).not.toBeChecked();
  await expect(button(dialog, '저장')).toBeDisabled();
  step('내장 아이콘과 커버, 본문 글꼴과 폭을 한 번에 저장');
  await radio(dialog, '잎').press('Space');
  await radio(dialog, '숲').check();
  await radio(dialog, '명조').check();
  await radio(dialog, '좁게').check();
  await checkControls(dialog);
  await shot(dialog, 'settings');
  const older = other.getByRole('dialog', { name: '페이지 꾸미기' });
  await button(other, '페이지 꾸미기').click();
  await radio(older, '별').check();
  await expect(button(older, '저장')).toBeEnabled();
  await button(dialog, '저장').press('Enter');
  await expect(dialog).toHaveCount(0);
  await expect(header(guest).locator('svg[data-cover="forest"]')).toBeVisible();
  await expect(header(guest).locator('.page-emblem')).toBeVisible();
  await expect(button(guest, '페이지 꾸미기')).toHaveCount(0);
  step('다른 탭의 오래된 설정으로 덮어쓰기 방지');
  await expect(older.getByRole('alert')).toContainText('페이지가 변경');
  await expect(button(older, '저장')).toBeDisabled();
  await other.keyboard.press('Escape');
  await expect(header(other)).toHaveAttribute('data-width', 'normal');
  await expect(body).toHaveCSS('max-width', '560px');
  await expect(body.locator('.ProseMirror').first()).toHaveCSS('font-family', /serif/);
  step('재열기 후 선택값과 본문 확인');
  await page.reload();
  await expect(page.locator('output')).toHaveText('저장됨');
  await expect(header(page)).toHaveAttribute('data-font', 'serif');
  await expect(body.locator('.ProseMirror').first()).toHaveText('미승인 관람 안내');
  await shot(page.locator('.doc-content'), 'desktop');
  await open.click();
  for (const name of ['잎', '숲', '명조', '좁게']) await expect(radio(dialog, name)).toBeChecked();
  await button(dialog, '기본값으로').click();
  await button(dialog, '저장').click();
  await expect(dialog).toHaveCount(0);
  await expect(header(guest)).toHaveCount(0);
  await expect(body).toHaveCSS('max-width', '720px');
  page.off('request', watch);
  expect(external).toEqual([]);
}

export async function mobileStyle(page, step) {
  step('영문 모바일 다크 모드의 선택 영역, 대비, 넓은 본문 확인');
  const dialog = page.getByRole('dialog', { name: 'Customize page' });
  const more = button(page, 'More document tools');
  const customize = button(page, 'Customize page');
  await expect(customize).toHaveCount(0);
  await expect(page.locator('.page-style')).toBeHidden();
  await more.click();
  await expect(customize).toBeVisible();
  const box = await customize.boundingBox();
  expect(Math.min(box.width, box.height)).toBeGreaterThanOrEqual(44);
  await customize.press('Enter');
  await page.keyboard.press('Escape');
  await expect(customize).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(more).toBeFocused();
  await expect(customize).toHaveCount(0);
  await more.click();
  await customize.click();
  for (const name of ['Star', 'Sunset', 'Mono', 'Wide']) await radio(dialog, name).check();
  await checkControls(dialog);
  await shot(page, 'mobile');
  await page.setViewportSize({ width: 360, height: 640 });
  await checkControls(dialog);
  await button(dialog, 'Save').click();
  await expect(dialog).toHaveCount(0);
  await more.click();
  await expect(customize).toHaveCount(0);
  await expect(page.locator('.page-style .page-emblem')).toBeVisible();
  await expect(page.locator('.page-style [data-cover="sunset"]')).toBeVisible();
  await expect(page.locator('.doc-body')).toHaveCSS('max-width', 'none');
  await expect(page.locator('.page-style')).toHaveAttribute('data-font', 'mono');
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await page.setViewportSize({ width: 390, height: 844 });
}
