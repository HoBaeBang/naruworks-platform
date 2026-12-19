import { expect } from '@playwright/test';
import { expandDatabaseTools, viewControls, whileCheckingAccess } from './database-views.mjs';

export async function databaseRowTemplates(page, mobile, address, step) {
  const { source, host, saved, dialog, panel, table, press, submit, add, open, shot } = viewControls(page);

  const templates = (tab = page) => press('행 템플릿', tab, panel(tab));
  const fill = (name, value) => dialog().getByLabel(name, { exact: true }).fill(value);
  const preview = (tab = page) => dialog(tab).locator('.row-template-preview');
  const title = '전시장 점검 · {{date}}';
  const date = /전시장 점검 · \d{4}-\d{2}-\d{2}/;
  await page.setViewportSize({ width: 1360, height: 1080 });
  await mobile.setViewportSize({ width: 390, height: 844 });
  step('인라인 표에서 열과 템플릿 생성');
  await page.goto(address);
  await saved();
  await add(host);
  await add(source);
  for (const [kind, name] of [['text', '위치'], ['status', '진행 단계'], ['date', '완료 예정일']]) {
    await press('속성 추가', page, panel());
    await dialog().getByLabel('속성 유형').selectOption(kind);
    await dialog().getByLabel('속성 이름', { exact: true }).fill(name);
    if (kind === 'status') {
      for (const [index, option] of ['검토 전', '작업 중', '완료'].entries())
        await dialog().getByLabel('선택지 이름 ' + (index + 1)).fill(option);
    }
    await submit('저장');
  }

  await templates();
  await fill('템플릿 이름', '개관 전 확인');
  await fill('행 제목', '{{member}}');
  await expect(dialog().getByRole('alert')).toContainText('변수');
  await expect(dialog().getByRole('button', { name: '저장' })).toBeDisabled();
  await fill('행 제목', title);
  await fill('본문', '시작 {{time}}\n안내판과 조명을 확인해 주세요.');
  await fill('위치', '본관 1층');
  await dialog().getByLabel('진행 단계').selectOption({ label: '검토 전' });
  await press('생성일', page, dialog());
  await expect(preview()).toContainText(date);
  await expect(preview()).toContainText(/시작 \d{2}:\d{2}/);
  await shot(page, 'edit');
  await submit('저장');
  await expect(table().getByRole('link')).toHaveCount(0);
  await templates();
  await expect(preview()).toContainText('본관 1층');
  await shot(page, 'preview');
  await press('행 만들기', page, dialog());
  await dialog().getByRole('link', { name: '새 행 열기' }).press('Enter');
  await expect(page.locator('.doc-page-title')).toHaveText(date);
  await expect(page.getByText('안내판과 조명을 확인해 주세요.', { exact: true }).first()).toBeVisible();
  await saved();
  await shot(page, 'created');
  const url = await open(source);
  await page.reload();
  await saved();
  await mobile.goto(url);
  await saved(mobile);
  await templates(mobile);
  await press('편집', mobile, dialog(mobile));
  await templates();
  await press('편집', page, dialog());
  await fill('위치', '별관 2층');
  await submit('저장');
  await expect(dialog(mobile).getByRole('alert')).toContainText('문서가 변경');
  await mobile.keyboard.press('Escape');
  await expect(table()).toContainText('본관 1층');
  step('연결한 표에서 응답 유실과 같은 변경 재시도');
  await open(host);
  await press('원본 연결');
  const picker = dialog().getByLabel('연결할 원본');
  await picker.selectOption(await picker.locator('option').filter({ hasText: source }).getAttribute('value'));
  await submit('원본 연결');

  await templates();
  await expect(preview()).toContainText('별관 2층');
  const attempts = [];
  await page.route('**/blocks', async route => {
    attempts.push(route.request().postDataJSON().changeId);
    if (attempts.length === 1) {
      expect((await route.fetch()).ok()).toBe(true);
      await route.abort('failed');
    } else await route.continue();
  });
  await press('행 만들기', page, dialog());
  await expect(dialog().getByRole('link', { name: '새 행 열기' })).toBeVisible();
  await page.keyboard.press('Escape');
  await page.unroute('**/blocks');
  expect(attempts).toHaveLength(2);
  expect(new Set(attempts).size).toBe(1);

  await expect(table().getByRole('link')).toHaveCount(2);
  await expect(table(mobile)).toContainText('별관 2층');
  await expect(table(mobile).getByRole('link')).toHaveCount(2);
  step('영문 다크 모드와 터치');
  await press('회원 메뉴', mobile);
  const profile = '**/api/v1/account/profile';
  const dark = mobile.waitForResponse(profile);
  await press('어둡게', mobile);
  expect((await dark).ok()).toBe(true);
  await expect(mobile.locator('html')).toHaveAttribute('data-theme', 'dark');
  const english = mobile.waitForResponse(profile);
  await press('EN', mobile);
  expect((await english).ok()).toBe(true);
  await expect(mobile.locator('output')).toHaveText('Saved');
  await mobile.keyboard.press('Escape');

  await expandDatabaseTools(mobile.locator('.db-panel'));
  await mobile.getByRole('button', { name: 'Row templates', exact: true }).tap();
  await expect(preview(mobile)).toContainText('별관 2층');
  await expect(preview(mobile)).toContainText(date);
  expect(await dialog(mobile).evaluate(d => d.scrollWidth <= d.clientWidth)).toBe(true);
  await shot(mobile, 'mobile');
  await dialog(mobile).getByRole('button', { name: 'Cancel' }).tap();
  await mobile.getByRole('button', { name: 'Account menu' }).click();
  await mobile.getByRole('button', { name: '한국어' }).click();
  await saved(mobile);
  await mobile.keyboard.press('Escape');
  await open(source);

  step('열 권한 변경 시 열린 초안 폐기와 템플릿 전체 가림');
  await templates(mobile);
  await press('편집', mobile, dialog(mobile));
  const restrict = async mode => {
    await press('열 권한');
    await dialog().getByLabel('대상 열').selectOption({ label: '위치' });
    await dialog().getByLabel('열 접근 범위').selectOption(mode);
    await submit('열 권한 저장');
  };
  await whileCheckingAccess(mobile, () => restrict('hidden'), async () => {
    await expect(dialog(mobile)).toHaveCount(0);
    await expect(mobile.locator('body')).not.toContainText('별관 2층');
  });
  await expect(table(mobile).getByRole('link')).toHaveCount(2);
  await expect(panel(mobile).getByRole('button', { name: '행 템플릿' })).toHaveCount(0);
  await expect(panel(mobile).locator('.db-actions')).not.toContainText('행 템플릿');
  await restrict('readOnly');
  await templates(mobile);
  await expect(preview(mobile)).toContainText('별관 2층');
  await expect(dialog(mobile).getByRole('button', { name: '행 만들기' })).toBeDisabled();
  await mobile.keyboard.press('Escape');
  step('정의 삭제 후 기존 행 보존');
  await templates();
  await press('삭제', page, dialog());
  await submit('템플릿 삭제');
  await page.reload();
  await saved();
  await expect(table().getByRole('link')).toHaveCount(2);
  await templates();
  await expect(dialog().getByLabel('템플릿 이름')).toHaveValue('');
}
