import { expect } from '@playwright/test';

export async function templates(page, url, step) {
  const button = (name) => page.getByRole('button', { name, exact: true });
  const title = page.getByRole('textbox', { name: '문서 제목' });
  const search = page.getByRole('searchbox');
  const preview = page.getByRole('dialog');
  const screen = page.locator('.doc-paper');
  const saved = () => expect(page.locator('output')).toHaveText('저장됨', { timeout: 10000 });
  const shot = async (name) => {
    if (process.env.TEMPLATE_SHOTS)
      await page.screenshot({
        path: process.env.TEMPLATE_SHOTS + '/' + name + '.png',
        fullPage: name !== 'preview',
      });
  };
  const blocks = (view) =>
    view.locator('.doc-block').evaluateAll((nodes) =>
      nodes.map((node) => ({
        kind: node.dataset.kind,
        depth: node.dataset.depth,
        checked: node.dataset.checked,
        body: node.querySelector('.ProseMirror').textContent,
        bold: node.querySelector('strong')?.textContent,
      })),
    );
  const writes = [];
  page.on('request', (req) => {
    if (req.method() === 'POST' && req.url().endsWith('/docs/documents'))
      writes.push(req.postDataJSON());
  });
  step('문서 템플릿 탐색·검색과 빈 문서로 복귀');
  await page.setViewportSize({ width: 1280, height: 850 });
  const start = url + '/docs';
  await page.goto(start);
  await expect(page.locator('.template-option')).toHaveCount(3);
  await shot('desktop');
  await search.fill('목록에 없는 이름');
  await expect(page.getByRole('status')).toContainText('일치하는 템플릿');
  await search.fill('후속 작업');
  await expect(page.locator('.template-option')).toHaveCount(1);
  await page.keyboard.press('Tab');
  const notes = button('회의록 미리보기');
  await expect(notes).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(preview).toContainText('주요 의견과 근거');
  await expect(preview.locator('.block-handle,[contenteditable=true]')).toHaveCount(0);
  await expect(preview.locator('.ProseMirror strong').first()).toHaveText('일시');
  await expect(preview.getByRole('checkbox').first()).toBeDisabled();
  await expect(preview.locator('[data-depth="1"]')).toContainText('주요 의견');
  await shot('preview');
  await page.keyboard.press('Escape');
  await expect(notes).toBeFocused();
  await expect(title).toHaveValue('');
  await notes.click();
  await button('이 템플릿 사용').click();
  await expect(title).toBeFocused();
  await expect(title).toHaveValue('회의록');
  await button('빈 문서로 변경').click();
  await expect(title).toHaveValue('');
  await page.getByRole('link', { name: '취소', exact: true }).click();
  await expect(page).toHaveURL(url + '/');
  expect(writes).toHaveLength(0);
  const storage = async () => (await page.request.get(url + '/api/v1/docs/storage-folder')).json();
  expect((await storage()).folderId).toBeNull();

  step('직접 정한 제목과 저장 폴더 유지, 중복 생성 차단');
  await page.goto(start);
  await title.fill('회의록');
  await notes.click();
  await button('이 템플릿 사용').click();
  await button('주간 계획 미리보기').click();
  await button('이 템플릿 사용').click();
  await expect(title).toHaveValue('회의록');
  await title.fill('서비스 기획 회의');
  await notes.click();
  const expected = await blocks(preview);
  await button('이 템플릿 사용').click();
  await expect(title).toHaveValue('서비스 기획 회의');
  await page.locator('.doc-location').click();
  await button('새 폴더').click();
  await page.getByRole('textbox', { name: '폴더 이름' }).fill('팀 기록');
  await button('만들기').click();
  await button('팀 기록').click();
  await button('이 폴더 사용').click();
  await expect(page.locator('.doc-location')).toContainText('팀 기록');
  await expect(title).toHaveValue('서비스 기획 회의');
  const folder = (await storage()).folderId;
  const submit = button('템플릿으로 만들기');
  let held;
  await page.route(
    '**/docs/documents',
    (route) => {
      held = route;
    },
    { times: 1 },
  );
  await submit.evaluate((el) => {
    el.click();
    el.click();
  });
  await expect.poll(() => Boolean(held)).toBe(true);
  await expect(submit).toBeDisabled();
  expect(writes).toEqual([
    { title: '서비스 기획 회의', folderId: folder, templateId: 'meeting-ko-v1' },
  ]);
  await held.continue();
  await saved();
  expect(await blocks(screen)).toEqual(expected);
  await expect(title).toHaveValue('서비스 기획 회의');
  step('사본 편집과 체크 후 재열기');
  await page.locator('.ProseMirror').first().fill('월요일 오후 3시');
  await saved();
  await page.getByRole('checkbox').first().click();
  await saved();
  await page.reload();
  await saved();
  await expect(page.locator('.ProseMirror').first()).toHaveText('월요일 오후 3시');
  await expect(page.getByRole('checkbox').first()).toBeChecked();
  await shot('copy');
  await page.goto(start);
  await notes.click();
  expect(await blocks(preview)).toEqual(expected);
  await preview.getByRole('button', { name: '취소', exact: true }).click();
  await expect(notes).toBeFocused();
  step('모바일 영어·어두운 테마와 두 번째 독립 사본');
  await page.setViewportSize({ width: 390, height: 844 });
  await button('회원 메뉴').click();
  await button('어둡게').click();
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
  await button('EN').click();
  const weekly = button('Preview Weekly plan');
  await expect(weekly).toBeVisible();
  await page.reload();
  await expect(weekly).toBeVisible();
  await shot('mobile');
  await weekly.click();
  await expect(preview.getByRole('separator')).toBeVisible();
  await expect(preview).toContainText('Weekly review');
  const english = await blocks(preview);
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  expect(await preview.evaluate((el) => el.scrollWidth <= el.clientWidth)).toBe(true);
  await button('Use template').click();
  await expect(page.getByRole('textbox', { name: 'Document title' })).toHaveValue('Weekly plan');
  await button('Create from template').click();
  await expect(page.locator('output')).toHaveText('Saved');
  expect(await blocks(screen)).toEqual(english);
  expect(writes).toHaveLength(2);
  expect(writes[1].folderId).toBe(folder);
}
