import { expect } from '@playwright/test';

export async function databaseRecords(page, editor, address, step) {
  const saved = (tab = page) => expect(tab.locator('output')).toHaveText('저장됨');
  const button = (name, tab = page) => tab.getByRole('button', { name, exact: true });
  const dialog = (tab = page) => tab.getByRole('dialog');
  const modal = dialog();
  const table = page.getByRole('table');
  const details = editor.locator('.db-panel dl');
  const first = table.locator('tbody tr').first().locator('td');
  const shot = async (name, locator) => {
    if (process.env.DOCS_PAGE_SHOTS)
      await locator.screenshot({ path: process.env.DOCS_PAGE_SHOTS + '/' + name + '.png' });
  };
  const save = async (tab = page) => {
    await button('저장', dialog(tab)).click();
    await expect(dialog(tab)).toHaveCount(0);
    await saved(tab);
  };
  const add = async (kind, name) => {
    await button('속성 추가').click();
    await modal.getByLabel('속성 유형').selectOption(kind);
    await modal.getByLabel('속성 이름').fill(name);
    if (kind === 'createdBy') await shot('property', modal);
    await save();
  };
  const row = async (name) => {
    await button('행 추가').click();
    await modal.getByLabel('행 제목').fill(name);
    await button('행 추가', modal).click();
    await expect(modal).toHaveCount(0);
    await saved();
  };
  step('행 생성 후 자동 번호와 생성 기록 표시');
  await page.setViewportSize({ width: 1280, height: 820 });
  await page.goto(address);
  await saved();
  await button('데이터베이스 만들기').click();
  await modal.getByLabel('데이터베이스 이름').fill('공연 일정');
  await button('데이터베이스 만들기', modal).click();
  await page.locator('.doc-tree').getByText('공연 일정').click();
  await saved();
  const source = page.url();
  await row('봄 음악회');
  await add('autoNumber', '번호');
  await add('createdBy', '등록자');
  await add('createdAt', '등록 시각');
  await row('여름 음악회');
  await expect(table.locator('tbody tr td:nth-child(2)')).toHaveText(['1', '2']);
  await expect(first.nth(2)).toHaveText('기획팀');
  await shot('table', page.locator('.db-panel'));
  await add('editedBy', '수정자');
  await add('editedAt', '수정 시각');
  await expect(table.locator('tbody button')).toHaveCount(0);
  const created = await first.nth(3).locator('time').getAttribute('datetime');
  expect(created).toMatch(/Z$/);
  await expect(first.nth(5).locator('time')).toHaveAttribute('datetime', created);
  await add('text', '장소');
  step('모바일 행 본문과 제목을 수정해도 최초 등록 유지');
  await editor.setViewportSize({ width: 390, height: 820 });
  await editor.goto(source);
  await saved(editor);
  await editor.getByRole('table').getByRole('link', { name: '봄 음악회' }).click();
  await saved(editor);
  // 값 편집은 dd, 속성 대화는 dt에서 시작한다. 각각의 대상과 권한을 따로 검증한다.
  const records = ['번호', '등록자', '등록 시각', '수정자', '수정 시각'];
  await expect(details.getByText('읽기 전용')).toHaveCount(5);
  await expect(details.locator('dd').getByRole('button')).toHaveCount(1);
  const editPlace = button('봄 음악회 · 장소 · 비어 있음', details.locator('dd'));
  await expect(editPlace).toBeEnabled();
  await editPlace.press('Enter');
  await expect(dialog(editor).getByLabel('장소', { exact: true })).toBeEditable();
  await editor.keyboard.press('Escape');
  await expect(dialog(editor)).toHaveCount(0);
  await expect(details.locator('dt').getByRole('button')).toHaveCount(6);
  for (const name of [...records, '장소']) {
    const entry = details.locator(':scope > div').filter({
      has: editor.locator('dt').filter({ hasText: name }),
    });
    const open = button('속성 댓글 · ' + name, entry.locator('dt'));
    await expect(open).toBeVisible();
    await expect(open).toBeEnabled();
    if (records.includes(name)) {
      await expect(entry.locator('dt small')).toHaveText('읽기 전용');
      await expect(entry.locator('dd').getByRole('button')).toHaveCount(0);
    } else {
      await expect(button('봄 음악회 · 장소 · 비어 있음', entry.locator('dd'))).toBeEnabled();
    }
    await open.press('Enter');
    const comments = dialog(editor);
    await expect(comments.getByLabel('댓글 대상').locator('option:checked')).toHaveText(name);
    if (records.includes(name)) {
      await expect(comments.getByText('읽기 전용', { exact: true })).toBeVisible();
      await expect(comments.locator('textarea')).toHaveCount(0);
    } else {
      await expect(comments.getByLabel('댓글 작성')).toBeEnabled();
    }
    await editor.keyboard.press('Escape');
    await expect(comments).toHaveCount(0);
    await expect(open).toBeFocused();
  }
  await editor.locator('.ProseMirror').first().fill('준비 사항');
  await expect(first.nth(4)).toHaveText('운영팀');
  await expect(first.nth(3).locator('time')).toHaveAttribute('datetime', created);
  const last = await first.nth(5).locator('time').getAttribute('datetime');
  expect(Date.parse(last)).toBeGreaterThan(Date.parse(created));
  await button('문서 도구 더보기', editor).click();
  await button('제목 변경', editor).click();
  await dialog(editor).getByLabel('페이지 제목').fill('봄 정기 연주회');
  await button('제목 변경', dialog(editor)).click();
  await expect(first.nth(0)).toHaveText('봄 정기 연주회');
  await expect(first.nth(5).locator('time')).not.toHaveAttribute('datetime', last);
  await editor.reload();
  await saved(editor);
  await expect(details.locator('time').first()).toHaveAttribute('datetime', created);
  await expect(details.locator('dd').nth(1)).toHaveText('기획팀');
  await expect(details.locator('dd').nth(3)).toHaveText('운영팀');
  expect(await editor.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await shot('mobile', details);
  step('원본 표의 셀 변경은 수정 기록만 갱신');
  await first.nth(6).getByRole('button').click();
  await modal.getByLabel('장소').fill('대극장');
  await save();
  await expect(details.locator('dd').nth(3)).toHaveText('기획팀');
  const changed = await first.nth(5).locator('time').getAttribute('datetime');
  step('열 개명·삭제·재생성 후 번호와 수정 시각 보존');
  await table.getByRole('button', { name: /^번호/ }).click();
  await modal.getByLabel('속성 이름').fill('접수 순번');
  await save();
  await table.getByRole('button', { name: /^접수 순번/ }).click();
  await button('속성 삭제', modal).click();
  await expect(modal).toContainText('같은 행 기록');
  await button('삭제 확인', modal).click();
  await expect(modal).toHaveCount(0);
  await add('autoNumber', '순번');
  await page.reload();
  await saved();
  await expect(table.locator('tbody tr td:last-child')).toHaveText(['1', '2']);
  await expect(first.nth(4).locator('time')).toHaveAttribute('datetime', changed);
  const hide = async (name) => {
    await button('열 권한').click();
    await modal.getByLabel('대상 열').selectOption({ label: name });
    await modal.getByLabel('열 접근 범위').selectOption('hidden');
    await button('열 권한 저장', modal).click();
    await expect(modal).toHaveCount(0);
    await expect(details.getByText(name, { exact: false })).toHaveCount(0);
    await expect(button('속성 댓글 · ' + name, details.locator('dt'))).toHaveCount(0);
  };
  step('마지막 수정 열을 숨긴 뒤 삭제해도 승인 정보 보호');
  await hide('장소');
  await expect(details.locator('dd').getByRole('button')).toHaveCount(0);
  await expect(details.getByText('미확인')).toHaveCount(2);
  await table.getByRole('button', { name: '장소', exact: true }).click();
  await button('속성 삭제', modal).click();
  await button('삭제 확인', modal).click();
  await expect(modal).toHaveCount(0);
  await editor.reload();
  await saved(editor);
  await expect(details.getByText('미확인')).toHaveCount(2);
  await expect(first.nth(4).locator('time')).toHaveAttribute('datetime', changed);
  await editor.locator('.ProseMirror').first().fill('무대 점검');
  await expect(first.nth(3)).toHaveText('운영팀');
  await expect(details.locator('time')).toHaveCount(2);
  step('생성자와 수정자 열을 숨기면 다른 기기에서 표시 이름 제거');
  await hide('등록자');
  await expect(details.getByText('운영팀')).toHaveCount(1);
  await hide('수정자');
  await expect(details.locator('time')).toHaveCount(2);
  await expect(details).not.toContainText(/기획팀|운영팀/);
  await editor.reload();
  await saved(editor);
  await expect(details.locator('time')).toHaveCount(2);
  await expect(details).not.toContainText(/기획팀|운영팀/);
}
