import { expect } from '@playwright/test';
import { readFile } from 'node:fs/promises';

export async function databaseFiles(page, mobile, address, step) {
  const saved = (tab = page) => expect(tab.locator('output')).toHaveText('저장됨');
  const button = (name, scope = page) => scope.getByRole('button', { name, exact: true });
  const dialog = (tab = page) => tab.getByRole('dialog');
  const shot = async (tab, name) => {
    if (process.env.DOCS_PAGE_SHOTS)
      await tab.screenshot({ path: process.env.DOCS_PAGE_SHOTS + '/' + name + '.png' });
  };
  const press = async (target) => {
    await expect(target).toBeEnabled();
    await target.press('Enter');
  };
  const submit = async (action, tab = page) => {
    await press(button(action, dialog(tab)));
    await expect(dialog(tab)).toHaveCount(0);
    await saved(tab);
  };
  const create = async (name) => {
    await button('데이터베이스 만들기').click();
    await dialog().getByLabel('데이터베이스 이름').fill(name);
    await submit('데이터베이스 만들기');
  };
  const open = async (name) => {
    await page.locator('.doc-tree').getByRole('link', { name, exact: true }).click();
    await saved();
    await expect(page.locator('.doc-page-title')).toHaveText(name);
    return page.url();
  };
  const add = '개막식 · 진행 자료 · 파일 첨부';
  const edit = '개막식 · 진행 자료 · 첨부 편집';
  const choose = (tab, name, data) => dialog(tab).getByLabel('파일 선택').setInputFiles({
    name, mimeType: 'text/plain', buffer: Buffer.from(data),
  });
  const download = async (tab, name, expected) => {
    const event = tab.waitForEvent('download');
    await press(button(name + ' 다운로드', tab));
    const file = await event;
    expect(file.suggestedFilename()).toBe(name);
    expect(await readFile(await file.path(), 'utf8')).toBe(expected);
  };

  step('첨부 속성과 행 생성, 빈 파일 거절');
  await page.setViewportSize({ width: 1320, height: 860 });
  await page.goto(address);
  await saved();
  await create('행사 일정');
  await create('운영 회의');
  const source = await open('행사 일정');
  await button('속성 추가').click();
  await dialog().getByLabel('속성 유형').selectOption('file');
  await dialog().getByLabel('속성 이름').fill('진행 자료');
  await submit('저장');
  await button('행 추가').click();
  await dialog().getByLabel('행 제목').fill('개막식');
  await submit('행 추가');
  await press(button(add));
  await choose(page, '빈 파일.txt', '');
  await expect(button('파일 첨부', dialog())).toBeDisabled();
  await expect(dialog().getByRole('alert')).toBeVisible();

  step('업로드 오류 후 선택한 파일 보존');
  await choose(page, '진행 순서.txt', '무대 점검');
  await page.evaluate(() => history.back());
  await expect(page.locator('.doc-content [role=alert]')).toContainText('저장한 뒤');
  await expect(page).toHaveURL(source);
  await expect(dialog().getByLabel('파일 선택')).toHaveValue(/진행 순서.txt/);
  await page.route('**/attachments?*', (route) => route.fulfill({ status: 500, json: {} }), { times: 1 });
  await press(button('파일 첨부', dialog()));
  await expect(dialog().getByRole('alert')).toContainText('저장하지 못했습니다');
  await expect(dialog().getByLabel('파일 선택')).toHaveValue(/진행 순서.txt/);
  // 오류 안내는 문서 재조회보다 먼저 표시된다. 재조회 중에는 제출할 수 없다.
  await saved();

  step('응답 유실 후 같은 파일 재전송, 재열기와 다운로드');
  const attempts = [];
  await page.route('**/attachments?*', async (route) => {
    attempts.push(new URL(route.request().url()).searchParams.get('changeId'));
    if (attempts.length === 1) {
      expect((await route.fetch()).ok()).toBe(true);
      await route.abort('failed');
    } else await route.continue();
  });
  await submit('파일 첨부');
  await page.unroute('**/attachments?*');
  expect(attempts.length).toBe(2);
  expect(attempts[0]).toBeTruthy();
  expect(attempts[1] === attempts[0]).toBe(true);
  await page.reload();
  await saved();
  await download(page, '진행 순서.txt', '무대 점검');
  await shot(page, 'table');

  step('구조 잠금과 모바일 행 상세에서 교체, 다른 기기의 선택 보존');
  await button('인라인으로 전환').click();
  await expect(button('전체 페이지로 전환')).toBeEnabled();
  await button('구조 잠금').click();
  await submit('구조 잠금');
  await mobile.setViewportSize({ width: 390, height: 830 });
  await mobile.goto(source);
  await saved(mobile);
  await mobile.getByRole('table').getByRole('link').press('Enter');
  await saved(mobile);
  await download(mobile, '진행 순서.txt', '무대 점검');
  await shot(mobile, 'mobile');
  expect(await mobile.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await button(edit, mobile).click();
  await choose(mobile, '안내문.txt', '안내 시작');
  await button(edit).click();
  await choose(page, '행사 기획안.txt', '최종 기획안');
  await submit('파일 교체', mobile);
  await expect(button('최신 파일 확인 후 계속', dialog())).toBeEnabled();
  await expect(button('파일 교체', dialog())).toBeDisabled();
  await expect(dialog().getByText("안내문.txt", { exact: true })).toBeVisible();
  await expect(dialog().getByLabel('파일 선택')).toHaveValue(/행사 기획안.txt/);
  await shot(dialog(), 'review');
  await button('최신 파일 확인 후 계속', dialog()).click();
  await submit('파일 교체');
  await download(mobile, '행사 기획안.txt', '최종 기획안');
  await button('구조 잠금 해제').click();
  await submit('구조 잠금 해제');

  step('인라인 표에서 제거하고 연결된 표에서 다시 첨부');
  await page.goto(address);
  await saved();
  await button(edit).click();
  await submit('첨부 제거');
  await expect(button(add, mobile)).toBeEnabled();
  await open('운영 회의');
  await button('원본 연결').click();
  await dialog().getByLabel('연결할 원본').selectOption({ index: 1 });
  await submit('원본 연결');
  await expect(page.getByRole('table')).toHaveAccessibleName('행사 일정');
  await button(add).click();
  await choose(page, '행사장 배치.txt', '출입구');
  await submit('파일 첨부');
  await download(mobile, '행사장 배치.txt', '출입구');
  await download(page, '행사장 배치.txt', '출입구');

  step('첨부 속성 숨김으로 모바일 선택 및 다운로드 도구 폐기');
  await button(edit, mobile).click();
  await choose(mobile, '미승인.txt', '저장 전');
  await open('행사 일정');
  await button('열 권한').click();
  await dialog().getByLabel('열 접근 범위').selectOption('hidden');
  await submit('열 권한 저장');
  await expect(dialog(mobile)).toHaveCount(0);
  await expect(mobile.getByText('행사장 배치.txt')).toHaveCount(0);
  await expect(button(edit, mobile)).toHaveCount(0);
  await mobile.reload();
  await saved(mobile);
  await expect(mobile.locator('.db-file')).toHaveCount(0);
  await download(page, '행사장 배치.txt', '출입구');
}
