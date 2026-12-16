import { expect } from '@playwright/test';
import { viewControls } from './database-views.mjs';

export async function databaseForms(page, editor, mobile, address, step) {
  const { source, host, add, dialog, panel, links, press, submit, saved, open, shot } =
    viewControls(page);
  const button = (name, tab = page) => tab.getByRole('button', { name, exact: true });
  const settings = () => press('회원 폼', page, panel());
  const title = dialog().getByLabel('폼 제목');
  const ok = dialog().getByRole('status');
  await page.setViewportSize({ width: 1360, height: 1040 });
  await mobile.setViewportSize({ width: 390, height: 844 });
  await page.context().grantPermissions(['clipboard-read', 'clipboard-write']);
  step('인라인 폼 구성 · 필수 질문 · 순서 · 미리보기');
  await page.goto(address);
  await saved();
  await add(host);
  await add(source);
  for (const [kind, name] of [
    ['number', '인원'],
    ['date', '날짜'],
    ['text', '내부 메모'],
  ]) {
    await press('속성 추가', page, panel());
    await dialog().getByLabel('속성 유형').selectOption(kind);
    await dialog().getByLabel('속성 이름', { exact: true }).fill(name);
    await submit('저장');
  }
  await settings();
  await title.fill('전시 해설 신청');
  await dialog().getByLabel('안내 문구').fill('참여할 날짜와 인원을 알려 주세요.');
  await dialog().getByLabel('제목 질문 문구').fill('신청자 이름');
  for (const label of ['인원', '날짜']) await dialog().getByLabel('질문 추가').selectOption({ label });
  await dialog().getByLabel('인원 질문 문구').fill('참여 인원');
  await dialog().getByLabel('필수').nth(1).check();
  await button('날짜 위로').click();
  await shot(page, 'builder');
  await button('미리보기').click();
  await expect(dialog().locator('.member-form label')).toHaveText([
    '신청자 이름 *',
    '날짜',
    '참여 인원 *',
  ]);
  await expect(button('응답 제출')).toBeDisabled();
  await shot(page, 'preview');
  await button('구성으로 돌아가기').click();
  await button('초안 저장').click();
  await expect(ok).toContainText('초안을 저장');
  await page.keyboard.press('Escape');
  await expect(links()).toHaveCount(0);

  step('연결한 표에서 다시 열기 · 게시 · 주소 복사');
  await open(host);
  await press('원본 연결');
  const picker = dialog().getByLabel('연결할 원본');
  await picker.selectOption(
    await picker.locator('option').filter({ hasText: source }).getAttribute('value'),
  );
  await submit('원본 연결');
  await settings();
  await expect(title).toHaveValue('전시 해설 신청');
  await button('회원에게 게시').click();
  await expect(ok).toContainText('게시했습니다');
  await button('주소 복사').click();
  await expect(ok).toContainText('복사했습니다');
  const url = await page.evaluate(() => navigator.clipboard.readText());
  expect(url.startsWith(new URL('/docs/forms#', address).href)).toBe(true);
  await page.keyboard.press('Escape');
  await editor.goto(address);
  await saved(editor);
  await expect(button('회원 폼', editor)).toHaveCount(0);
  step('원본 권한 없는 영어 회원 · 모바일 다크 모드 · 필수 검증 및 응답 유실 재시도');
  let docRequests = 0;
  mobile.on('request', (req) => {
    if (req.url().includes('/docs/documents/')) docRequests++;
  });
  await mobile.goto(url);
  const form = mobile.locator('.member-form');
  await expect(form).toContainText('Members only');
  await expect(mobile.locator('body')).not.toContainText(/내부 메모|전시 준비|업무 목록/);
  await expect(mobile.locator('html')).toHaveAttribute('data-theme', 'dark');
  expect(await mobile.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  const send = button('Submit response', mobile);
  await send.click();
  await expect(form.getByLabel('신청자 이름')).toBeFocused();
  await form.getByLabel('신청자 이름').fill('새 참가자');
  await form.getByLabel('날짜').fill('2027-01-02');
  await form.getByLabel('참여 인원').fill('3');
  await shot(mobile, 'response');
  await mobile.route('**/api/v1/docs/forms/*', async (route) => {
    if (route.request().method() !== 'POST') return route.continue();
    await route.fetch();
    await route.abort('failed');
  });
  await send.click();
  await expect(form.getByRole('alert')).toBeVisible();
  await mobile.unroute('**/api/v1/docs/forms/*');
  await send.click();
  await expect(form).toContainText('Response submitted');
  await shot(mobile, 'submitted');
  expect(docRequests).toBe(0);
  step('연결·인라인 실시간 동기화와 원본 재열기');
  await expect(links()).toHaveText(['새 참가자']);
  await expect(links(editor)).toHaveText(['새 참가자']);
  await shot(page, 'linked');
  await open(source);
  await page.reload();
  await saved();
  await expect(links()).toHaveText(['새 참가자']);
  await expect(panel()).toContainText('2027-01-02');
  await shot(page, 'source');
  step('열린 응답 화면에서 중지 반영과 이전 주소 차단');
  await mobile.reload();
  await expect(send).toBeVisible();
  await settings();
  await button('접수 중지').click();
  await expect(ok).toContainText('폐기했습니다');
  await expect(mobile.getByText('This form is unavailable.')).toBeVisible({ timeout: 11000 });
  await mobile.reload();
  await expect(mobile.getByText('This form is unavailable.')).toBeVisible();
  await expect(mobile.locator('body')).not.toContainText('전시 해설 신청');
}
