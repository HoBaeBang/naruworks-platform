import { expect } from '@playwright/test';

export async function inline(page, step) {
  const text = page.locator('.ProseMirror').first();
  const bar = page.getByRole('group', { name: '선택 서식' });
  const press = (name) => bar.getByRole('button', { name, exact: true }).click();
  const saved = () => expect(page.locator('output')).toHaveText('저장됨', { timeout: 10000 });
  const shot = async (name) => {
    if (process.env.INLINE_SHOTS)
      await page.screenshot({
        path: process.env.INLINE_SHOTS + '/' + name + '.png',
        fullPage: true,
      });
  };
  async function select(phrase) {
    await text.focus();
    await text.evaluate((el, value) => {
      const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
      let node;
      while ((node = walker.nextNode())) {
        const index = node.data.indexOf(value);
        if (index < 0) continue;
        window.getSelection().setBaseAndExtent(node, index, node, index + value.length);
        return;
      }
      throw new Error('선택할 구간이 없습니다.');
    }, phrase);
    await expect(bar).toBeVisible();
  }
  step('한글과 이모지 범위 서식과 단축키');
  await text.focus();
  await page.keyboard.insertText('첫 번째 공개일은 금요일입니다. 🚤');
  await page.keyboard.press('Shift+Enter');
  await page.keyboard.insertText('디자인 검토 후 배포 안내를 확인하세요.');
  await page.keyboard.press('Shift+Enter');
  await page.keyboard.insertText('변경 사항은 회의록에 남겨 주세요.');
  await saved();
  await select('금요일');
  await page.keyboard.press('Control+b');
  await expect(text.locator('strong')).toHaveText('금요일');
  await saved();
  await select('금요일');
  await press('배경색');
  await press('노랑');
  await expect(text.locator('[data-highlight=amber]')).toHaveText('금요일');
  await select('디자인 검토');
  await press('글자색');
  await press('파랑');
  await expect(text.locator('[data-color=blue]')).toHaveText('디자인 검토');
  step('링크 검증과 원격 표시');
  const other = await page.context().newPage();
  await other.goto(page.url());
  await expect(other.locator('output')).toHaveText('저장됨');
  await select('배포 안내');
  await page.keyboard.press('Control+k');
  const url = bar.getByRole('textbox', { name: '링크 주소' });
  await url.fill('/invalid');
  await press('링크 적용');
  await expect(url).toBeVisible();
  await url.fill('https://example.org/release');
  await press('링크 적용');
  await saved();
  await expect(other.locator('.ProseMirror a')).toHaveAttribute(
    'href',
    'https://example.org/release',
    { timeout: 10000 },
  );
  await select('회의록');
  await press('인라인 코드');
  await expect(text.locator('code')).toHaveText('회의록');
  await saved();
  await select('금요일');
  await expect(bar.getByRole('button', { name: '굵게' })).toHaveAttribute('aria-pressed', 'true');
  await shot('desktop');
  await page.setViewportSize({ width: 390, height: 844 });
  await select('배포 안내');
  await press('링크');
  await expect(url).toHaveValue('https://example.org/release');
  expect(await bar.evaluate((el) => el.getBoundingClientRect().right)).toBeLessThanOrEqual(390);
  await shot('mobile');
  step('모바일 링크 해제와 실행 취소, 재열기');
  await press('링크 해제');
  await expect(text.locator('a')).toHaveCount(0);
  await saved();
  await page.getByRole('button', { name: '문서 도구 더보기' }).click();
  await page.locator('.doc-tools').getByRole('button', { name: '실행 취소', exact: true }).click();
  await saved();
  await expect(text.locator('a')).toHaveText('배포 안내');
  await page.reload();
  await saved();
  await expect(text.locator('strong')).toHaveText('금요일');
  await expect(text.locator('a')).toHaveText('배포 안내');
  await select('🚤');
  await page.keyboard.press('Control+i');
  await expect(text.locator('em')).toHaveText('🚤');
  await select('공개일');
  await page.keyboard.press('Alt+F10');
  await expect(bar.getByRole('button', { name: '굵게' })).toBeFocused();
  await press('밑줄');
  await expect(text.locator('u')).toHaveText('공개일');
  await select('변경 사항');
  await press('취소선');
  await expect(text.locator('s')).toHaveText('변경 사항');
  await saved();
  await other.close();
  await page.setViewportSize({ width: 1280, height: 720 });
}
