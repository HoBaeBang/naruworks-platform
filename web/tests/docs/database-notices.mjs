import { expect } from '@playwright/test';
import { viewControls, whileCheckingAccess } from './database-views.mjs';

export async function databaseNotices(page, mobile, second, address, step) {
  const { source, saved, dialog, panel, table, press, submit, add, open, shot } = viewControls(page);
  const fill = (name, value) => dialog().getByLabel(name, { exact: true }).fill(value);
  const select = (name, label) => dialog().getByRole('combobox', { name, exact: true }).selectOption({ label });
  const rules = () => press('자동화', page, panel());
  const today = new Date(Date.now() + 9 * 3600000).toISOString().slice(0, 10);
  const row = '수묵 산수화';
  const notices = (tab = page) => tab.getByRole('button', { name: '알림함', exact: true });
  await page.setViewportSize({ width: 1360, height: 1040 });
  await mobile.setViewportSize({ width: 390, height: 844 });
  await second.setViewportSize({ width: 1280, height: 920 });
  step('인라인 표에 새 행이 추가되면 규칙 저장자에게 알림');
  await page.goto(address);
  await saved();
  await add(source);
  for (const [kind, name] of [['assignee', '보존 담당'], ['text', '상태'], ['date', '반입일']]) {
    await press('속성 추가', page, panel());
    await dialog().getByLabel('속성 유형').selectOption(kind);
    await fill('속성 이름', name);
    await submit('저장');
  }
  await rules();
  await fill('규칙 이름', '새 작품 접수');
  await select('작업 선택', '내부 알림');
  await expect(dialog()).toContainText('저장하면 나에게');
  await submit('규칙 저장');
  await press('행 추가', page, panel());
  await fill('행 제목', row);
  await submit('행 추가');
  await expect(notices()).toContainText('1');
  await press('알림함');
  await expect(dialog()).toContainText('행 추가');
  await expect(dialog()).toContainText(row);
  await page.keyboard.press('Escape');
  const url = await open(source);
  await mobile.goto(url);
  await saved(mobile);
  await press(row + ' · 보존 담당 · 비어 있음', mobile, table(mobile));
  await press('나에게 지정', mobile, dialog(mobile));
  await expect(dialog(mobile).getByRole('radio')).toBeChecked();
  await submit('저장', mobile);
  await expect(table().getByRole('button', { name: /보존 담당 · 비어 있음/ })).toHaveCount(0);
  step('속성 변경과 날짜 도래 시 해당 행의 담당자에게만 전달');
  for (const [name, trigger] of [['상태 변경 알림', '상태 · 속성 변경'], ['반입 당일 알림', '반입일 · 날짜 도래']]) {
    await rules();
    await press('새 규칙', page, dialog());
    await fill('규칙 이름', name);
    await select('실행 시점', trigger);
    if (trigger.includes('날짜')) await fill('실행 시각 · 한국 시간', '00:00');
    await select('작업 선택', '내부 알림');
    await select('받는 사람', '보존 담당 · 해당 행 담당자');
    if (trigger.includes('날짜')) await shot(page, 'rule');
    await submit('규칙 저장');
  }
  for (const [name, value] of [['상태', '포장 완료'], ['반입일', today]]) {
    await press(row + ' · ' + name + ' · 비어 있음', page, table());
    await fill(name, value);
    await submit('저장');
  }
  await press('페이지 트리', mobile);
  await expect(notices(mobile)).toContainText('2', { timeout: 15000 });
  await expect(notices()).toContainText('1');
  await press('알림함', mobile);
  await expect(dialog(mobile)).toContainText('날짜 도래');
  await expect(dialog(mobile)).not.toContainText('포장 완료');
  await second.goto(url);
  await saved(second);
  await press('알림함', second);
  await expect(dialog(second)).toContainText('미확인 알림 · 2');
  await dialog(second).getByRole('button', { name: '읽음 표시' }).last().press('Enter');
  await expect(dialog(second)).toContainText('미확인 알림 · 1');
  await expect(dialog(mobile)).toContainText('미확인 알림 · 1', { timeout: 10000 });
  await shot(second, 'inbox');
  step('열 제한을 재확인하는 동안 알림과 미확인 수 숨김');
  const limit = async mode => {
    await press('열 권한');
    await dialog().getByLabel('대상 열').selectOption({ label: '보존 담당' });
    await dialog().getByLabel('열 접근 범위').selectOption(mode);
    await submit('열 권한 저장');
  };
  await whileCheckingAccess(mobile, () => limit('hidden'), async () => {
    await expect(dialog(mobile)).toHaveCount(0);
    await expect(notices(mobile)).toHaveCount(0);
  });
  await expect(notices(mobile)).toContainText('0');
  await press('알림함', mobile);
  await expect(dialog(mobile)).toContainText('표시할 알림이 없습니다.');
  await mobile.keyboard.press('Escape');
  await limit('inherit');
  await expect(notices(mobile)).toContainText('1');
  step('영문 모바일 다크 모드에서 행 열기와 읽음 동기화');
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
  if (!(await mobile.getByRole('button', { name: 'Notifications', exact: true }).isVisible()))
    await mobile.locator('.doc-path button[aria-expanded]').first().tap();
  await mobile.getByRole('button', { name: 'Notifications', exact: true }).tap();
  await expect(dialog(mobile)).toContainText('Unread in this document · 1');
  await expect(dialog(mobile)).toContainText('Date reached');
  expect(await dialog(mobile).evaluate(d => d.scrollWidth <= d.clientWidth)).toBe(true);
  await shot(mobile, 'mobile');
  await dialog(mobile).getByRole('button', { name: 'Open row' }).first().tap();
  await expect(mobile.locator('.doc-page-title')).toHaveText(row);
  await expect(notices(second)).toContainText('0', { timeout: 15000 });
  await expect(notices()).toContainText('1');
}
