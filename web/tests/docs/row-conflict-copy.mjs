import { expect } from '@playwright/test';
import { viewControls } from './database-views.mjs';

const button = (scope, name) => scope.getByRole('button', { name, exact: true });
const body = (page) => page.locator('.doc-body .ProseMirror');

export async function rowConflictCopy(owner, editor, address, step) {
  const { saved, dialog, shot } = viewControls(owner);
  const create = async (action, field, name, submit = action) => {
    await button(owner, action).click();
    await dialog().getByLabel(field).fill(name);
    await button(dialog(), submit).press('Enter');
    await expect(dialog()).toHaveCount(0);
    await saved();
  };
  const limit = async (mode) => {
    await button(owner, '행 권한').press('Enter');
    await dialog().getByLabel('대상 행').selectOption({ label: '1 · 개막식' });
    await dialog().getByLabel('행 접근 범위').selectOption(mode);
    await button(dialog(), '행 권한 저장').press('Enter');
    await expect(dialog()).toHaveCount(0);
    await saved();
  };

  step('소유자가 표와 행을 만들고 공유 편집자가 모바일로 같은 행을 연다');
  await owner.setViewportSize({ width: 1360, height: 920 });
  await editor.setViewportSize({ width: 390, height: 844 });
  await owner.goto(address);
  await saved();
  await create('데이터베이스 만들기', '데이터베이스 이름', '전시 일정');
  await owner.locator('.doc-tree').getByText('전시 일정').click();
  await saved();
  const source = owner.url();
  await create('행 추가', '행 제목', '개막식');
  await create('속성 추가', '속성 이름', '장소', '저장');
  await button(owner, '개막식 · 장소 · 비어 있음').press('Enter');
  await dialog().getByLabel('장소').fill('별관 전시장');
  await button(dialog(), '저장').press('Enter');
  await saved();
  await owner.getByRole('table').getByRole('link', { name: '개막식' }).click();
  await saved();
  const row = owner.url();
  await body(owner).fill('금요일 개막');
  await saved();
  await editor.goto(row);
  await expect(editor.locator('output')).toHaveText('Saved');
  await expect(editor.locator('html')).toHaveAttribute('data-theme', 'dark');
  await expect(editor.locator('.db-panel')).toContainText('별관 전시장');

  step('본문의 같은 범위를 바꾸고 승인 전 입력까지 포함한 사본을 새 탭으로 연다');
  let delayed;
  await editor.route('**/changes', (route) => { delayed = route; }, { times: 1 });
  await body(editor).fill('화요일 개막');
  await expect.poll(() => Boolean(delayed)).toBe(true);
  await body(owner).fill('목요일 개막');
  await saved();
  await body(editor).fill('화요일 개막 🎨');
  await delayed.continue();
  const link = editor.locator('.doc-conflict').getByRole('link', { name: /Open copy/ });
  await expect(link).toContainText('문서 (충돌 사본)');
  await link.focus();
  await expect(link).toBeFocused();
  await shot(editor, 'row-mobile');
  const next = editor.context().waitForEvent('page');
  await link.press('Enter');
  const copy = await next;
  await expect(body(copy)).toHaveText(['화요일 개막 🎨']);
  await expect(body(copy)).toBeEditable();
  await expect(copy.locator('body')).not.toContainText(/별관 전시장|목요일 개막|개막식/);
  await expect(copy.locator('.db-panel')).toHaveCount(0);
  const copyAddress = copy.url();
  await expect(body(owner)).toHaveText('목요일 개막');
  await owner.goto(source);
  await saved();

  step('다른 행을 바꾸지 않고 대상 행을 숨기면 원본과 열린 사본에서 본문이 사라진다');
  await limit('hidden');
  for (const tab of [editor, copy]) {
    await expect(body(tab)).toHaveCount(0, { timeout: 10000 });
    await expect(tab.locator('body')).not.toContainText(/별관 전시장|화요일 개막|목요일 개막/);
    await expect(tab.locator('.doc-conflict')).toHaveCount(0);
  }
  step('행 제한을 해제해도 과거 사본에 접근할 수 없고 소유자만 확인할 수 있다');
  await limit('inherit');
  await editor.goto(row);
  await expect(body(editor)).toHaveText('목요일 개막');
  await copy.reload();
  await expect(copy.getByRole('alert')).toContainText('Check your sign-in');
  await expect(body(copy)).toHaveCount(0);
  await owner.goto(copyAddress);
  await saved();
  await expect(body(owner)).toHaveText(['화요일 개막 🎨']);
  await shot(owner, 'row-owner');
}
