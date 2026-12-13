import { expect } from '@playwright/test';

export async function sources(page, step) {
  const cards = page.locator('.doc-source');
  const dialog = page.locator('.source-editor');
  const raw = dialog.getByRole('textbox', { name: '원문' });
  const shot = async (name) => {
    if (process.env.SOURCE_SHOTS)
      await page.screenshot({
        path: process.env.SOURCE_SHOTS + '/' + name + '.png',
        fullPage: name === 'desktop',
      });
  };
  const menu = (name) => page.getByRole('menuitem', { name, exact: true }).click();
  const saved = () => expect(page.locator('output')).toHaveText('저장됨', { timeout: 10000 });
  async function start(name, index) {
    if (index) {
      await page.locator('.block-handle').last().click();
      await menu('아래에 추가');
      await saved();
    }
    await page.locator('.ProseMirror').nth(index).focus();
    await page.keyboard.press('/');
    await menu(name);
    await expect(raw).toBeFocused();
  }
  async function save() {
    await dialog.getByRole('button', { name: '원문 저장' }).click();
    await expect(dialog).toHaveCount(0);
    await saved();
  }
  const edit = (i) => cards.nth(i).getByRole('button', { name: '원문 편집' }).click();
  step('코드 언어와 특수문자 보존');
  await start('코드 블록', 0);
  await dialog.getByRole('combobox').selectOption('typescript');
  const code =
    'function progress(done: number, total: number) {\n  return total < 1 ? 0 : Math.round((done / total) * 100);\n}';
  await raw.fill(code);
  await expect(dialog.locator('.hljs-keyword').first()).toBeVisible();
  await save();
  await expect(cards.first().locator('pre')).toHaveText(code);
  step('수식 오류 수정과 미리보기');
  await start('수식', 1);
  await raw.fill('\\frac{1}');
  await expect(dialog.locator('[data-state="error"]')).toBeVisible();
  await raw.fill('P = \\frac{n_{\\mathrm{done}}}{n_{\\mathrm{total}}} \\times 100\\%');
  await expect(dialog.locator('.katex')).toBeVisible();
  await save();
  step('잘못된 Mermaid 구문 저장과 복구');
  await start('Mermaid 다이어그램', 2);
  const broken = 'flowchart LR\n  A[기획] --> B[';
  await raw.fill(broken);
  await expect(dialog.locator('[data-state="error"]')).toBeVisible({ timeout: 15000 });
  await save();
  await page.reload();
  await saved();
  await expect(cards.last().locator('[data-state="error"]')).toBeVisible({ timeout: 15000 });
  await edit(2);
  await expect(raw).toHaveValue(broken);
  const flow =
    'flowchart LR\n  A[기획] --> B[개발]\n  B --> C{검토}\n  C -->|승인| D[출시]\n  C -->|수정| B';
  await raw.fill(flow);
  await expect(dialog.locator('[data-state="ready"]')).toBeVisible({ timeout: 15000 });
  await expect(dialog.frameLocator('iframe').locator('svg')).toBeVisible();
  await expect(dialog.locator('iframe')).toHaveAttribute('sandbox', 'allow-scripts');
  await shot('editor');
  await save();
  step('원문 재열기와 모바일 편집');
  await page.reload();
  await saved();
  await expect(cards).toHaveCount(3);
  await expect(cards.last().locator('[data-state="ready"]')).toBeVisible({ timeout: 15000 });
  await expect(cards.nth(1).locator('.katex')).toBeVisible();
  await expect(cards.first().locator('.hljs-keyword').first()).toBeVisible();
  await page.setViewportSize({ width: 1280, height: 1120 });
  const diagram = page.frameLocator('iframe').locator('svg');
  await expect(diagram).toBeVisible();
  await expect(diagram).toContainText('출시');
  await page.evaluate(() => document.fonts.ready);
  await shot('desktop');
  step('다이어그램 이동 후 다시 표시');
  await page.locator('.block-handle').last().click();
  await menu('위로 이동');
  await saved();
  await expect(cards.nth(1).frameLocator('iframe').locator('svg')).toBeVisible();
  await page.locator('.block-handle').nth(1).click();
  await menu('아래로 이동');
  await saved();
  await expect(cards.last().frameLocator('iframe').locator('svg')).toBeVisible();
  await edit(0);
  await expect(raw).toHaveValue(code);
  await expect(dialog.getByRole('combobox')).toHaveValue('typescript');
  await dialog.getByRole('button', { name: '취소' }).click();
  await page.setViewportSize({ width: 390, height: 844 });
  await edit(2);
  await expect(raw).toHaveValue(flow);
  await expect(dialog.locator('[data-state="ready"]')).toBeVisible({ timeout: 15000 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await shot('mobile');
  await dialog.getByRole('button', { name: '취소' }).click();
  await page.setViewportSize({ width: 1280, height: 720 });
}
