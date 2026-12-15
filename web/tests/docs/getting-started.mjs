import { expect } from '@playwright/test';

export async function gettingStarted(page, mobile, url, step) {
  const home = url + '/docs';
  const title = '나루닥스 시작하기';
  const button = (name, tab = page) => tab.getByRole('button', { name, exact: true });
  const saved = () => expect(page.locator('output')).toHaveText('저장됨', { timeout: 10000 });
  const shot = async (name, tab = page) => {
    if (process.env.GUIDE_SHOTS)
      await tab.screenshot({ path: process.env.GUIDE_SHOTS + '/' + name + '.png' });
  };
  const view = (name) =>
    page.getByLabel('보기 선택').selectOption({ label: name ? '공용 · ' + name : '기본 표' });
  const select = (name) => button(name).click();
  await page.setViewportSize({ width: 1440, height: 1024 });
  await mobile.setViewportSize({ width: 390, height: 844 });
  step('홈에서 진입, 저장 취소와 최초 생성');
  await page.goto(url);
  await page.getByRole('link', { name: '나루닥스', exact: true }).click();
  await expect(page.getByRole('heading', { name: title })).toBeVisible();
  await expect(page.locator('.template-option')).toHaveCount(3);
  await shot('start');
  await select('취소');
  await expect(page.locator('.docs-recents')).toContainText('아직');
  const folder = async () => (await page.request.get(url + '/api/v1/docs/storage-folder')).json();
  expect((await folder()).folderId).toBeNull();
  await page.reload();
  const change = () => page.locator('.docs-confirm button').first().click();
  await change();
  await expect(button('/naru-docs에 만들고 열기')).toBeVisible();
  await select('취소');
  expect((await folder()).folderId).toBeNull();
  await change();
  await select('새 폴더');
  await page.getByRole('textbox', { name: '폴더 이름' }).fill('워크숍');
  await select('만들기');
  await select('워크숍');
  await select('이 폴더에 만들고 열기');
  await saved();
  expect((await folder()).name).toBe('워크숍');
  const guide = page.url();
  await expect(page.getByLabel('문서 제목')).toHaveValue(title);
  await expect(page.locator('.doc-tree')).toContainText('데이터베이스 활용');
  await expect(page.locator('.db-views')).toBeVisible();
  await shot('guide');
  step('본문 편집과 체크 저장');
  const sentence = page.locator('.ProseMirror').nth(1);
  await sentence.click();
  await page.keyboard.press('End');
  await page.keyboard.insertText(' 금요일에 만나요.');
  await saved();
  await page.getByRole('checkbox').first().click();
  await saved();
  step('실제 보드에서 이동 후 표의 상태와 수치 편집');
  await view('보드');
  await select('참석자 초대 · 카드 이동');
  await page.getByLabel('이동할 열').selectOption({ label: '완료' });
  await select('이동 확인');
  await saved();
  await view();
  await expect(page.getByRole('button', { name: '참석자 초대 · 상태 · 완료' })).toBeVisible();
  await select('참석자 초대 · 예상 시간 · 2');
  const dialog = page.getByRole('dialog');
  await dialog.getByLabel('예상 시간').fill('5');
  await dialog.getByRole('button', { name: '저장', exact: true }).click();
  await saved();
  step('일정·타임라인·차트·대시보드 원본 검증');
  await view('캘린더');
  await expect(page.locator('.db-calendar')).toBeVisible();
  await view('타임라인');
  await expect(page.locator('.db-time')).toBeVisible();
  await view('차트');
  const sum = page.locator('figure tfoot td').first();
  await expect(sum).toHaveText('10');
  await view('대시보드');
  await expect(sum).toHaveText('10');
  await page.locator('.db-views').evaluate((el) => el.scrollIntoView({ block: 'start' }));
  await shot('dashboard');
  await page.reload();
  await saved();
  await expect(sentence).toContainText('금요일에 만나요.');
  await expect(page.getByRole('checkbox').first()).toBeChecked();
  await view('대시보드');
  await expect(sum).toHaveText('10');
  step('재방문, 즐겨찾기와 도움말 사본');
  await page.goto(home);
  await select(title + ' 즐겨찾기');
  await select('즐겨찾기');
  await expect(page.locator('.docs-recents a')).toHaveAttribute('href', new URL(guide).pathname);
  await page.reload();
  await expect(button(title + ' 즐겨찾기')).toHaveAttribute('aria-pressed', 'true');
  await shot('home');
  const draft = page.getByRole('textbox', { name: '문서 제목' });
  await draft.fill('작성 중인 제목');
  await page.route(
    '**/api/v1/docs/home',
    (route) => route.fulfill({ json: { firstVisit: false, documents: [] } }),
    { times: 1 },
  );
  await expect(page.locator('.docs-recents a')).toHaveCount(0, { timeout: 15000 });
  await expect(draft).toHaveValue('작성 중인 제목');
  await select('도움말 · ' + title);
  await select('새 사본 만들기');
  await saved();
  expect(page.url()).not.toBe(guide);
  await expect(page.getByRole('checkbox').first()).not.toBeChecked();
  step('영문 계정과 모바일 페이지 트리');
  await mobile.goto(home);
  await button('Create here and open', mobile).click();
  await expect(mobile.locator('output')).toHaveText('Saved');
  await expect(mobile.getByLabel('Document title')).toHaveValue('Getting started with Naru Docs');
  await expect(mobile.locator('.db-views')).toBeVisible();
  expect(await mobile.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(
    390,
  );
  await shot('mobile', mobile);
  await button('Page tree', mobile).click();
  await mobile.locator('.doc-tree').getByText('Using databases').click();
  await expect(mobile.locator('.doc-body')).toContainText('Charts and dashboard');
}
