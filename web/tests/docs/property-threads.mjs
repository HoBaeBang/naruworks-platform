import { expect } from '@playwright/test';
import { viewControls } from './database-views.mjs';

export async function propertyThreads(owner, guest, address, step) {
  const { dialog, shot, saved, press, submit, table, field } = viewControls(owner);
  const button = (scope, name) => scope.getByRole('button', { name, exact: true });
  const enter = async (scope, name) => button(scope, name).press('Enter');
  const close = async (page) => {
    await page.keyboard.press('Escape');
    await expect(dialog(page)).toHaveCount(0);
  };
  const title = '첫 전시 안내';
  const initial = '전시장';
  const renamed = '전시 장소';
  const body = '휠체어로 입장할 수 있는 출입구도 안내해 주세요.';
  const scope = async (mode) => {
    await press('열 권한');
    await dialog().getByLabel('대상 열').selectOption({ label: renamed });
    await dialog().getByLabel('열 접근 범위').selectOption(mode);
    await submit('열 권한 저장');
  };
  await owner.setViewportSize({ width: 1360, height: 960 });
  await guest.setViewportSize({ width: 390, height: 844 });
  await owner.goto(address);
  await saved();
  await press('데이터베이스 만들기');
  await dialog().getByLabel('데이터베이스 이름').fill('전시 준비');
  await submit('데이터베이스 만들기');
  await owner.locator('.doc-tree').getByText('전시 준비').click();
  await saved();
  const db = owner.url();
  await press('행 추가');
  await dialog().getByLabel('행 제목').fill(title);
  await submit('행 추가');
  for (const name of [initial, '운영 시간']) {
    await press('속성 추가');
    await dialog().getByLabel('속성 이름').fill(name);
    await submit('저장');
  }
  await press(title + ' · ' + initial + ' · 비어 있음', owner, table());
  await dialog().getByLabel(initial, { exact: true }).fill('본관');
  await submit('저장');
  const route = await table().getByRole('link', { name: title }).getAttribute('href');
  await guest.goto(new URL(route, address).href);
  await expect(guest.locator('output')).toHaveText('보기 전용');
  step('댓글 회원이 행 상세의 속성 옆에서 키보드로 대화 시작');
  await enter(guest, '속성 댓글 · ' + initial);
  await expect(dialog(guest).getByLabel('댓글 대상').locator('option:checked')).toHaveText(initial);
  await dialog(guest).getByLabel('댓글 작성').fill(body);
  await enter(dialog(guest), '댓글 등록');
  await expect(dialog(guest).locator('.thread-entry').getByText(body)).toBeVisible();
  await close(guest);
  await expect(button(guest, '속성 댓글 · ' + initial)).toBeFocused();
  step('값과 이름이 바뀐 뒤 피드에서 같은 대화와 현재 속성으로 이동');
  await press(initial);
  await dialog().getByLabel('속성 이름').fill(renamed);
  await submit('저장');
  await press(title + ' · ' + renamed + ' · 본관', owner, table());
  await dialog().getByLabel(renamed, { exact: true }).fill('별관 전시실');
  await submit('저장');
  await field('보기 형식').selectOption('feed');
  await enter(owner, title + ' · 댓글');
  await expect(dialog().getByText(body)).toBeVisible();
  await expect(dialog().locator('.thread-anchor')).toContainText(renamed);
  await enter(dialog(), '답글');
  await dialog().getByLabel('답글 작성').fill('별관의 동쪽 출입구로 안내할게요.');
  await enter(dialog(), '답글 등록');
  await expect(dialog().locator('.thread-entry')).toHaveCount(2);
  await shot(owner, 'desktop');
  await dialog().getByRole('link', { name: '속성으로 이동' }).press('Enter');
  const active = (page) => page.locator('.doc-property:focus');
  await expect(active(owner)).toContainText('별관 전시실');
  await shot(owner, 'highlight');
  await owner.goto(db);
  await saved();
  step('다른 기기에서 영문 다크 모드와 속성 선택·이동');
  await button(guest, '회원 메뉴').click();
  for (const name of ['어둡게', 'EN']) {
    const written = guest.waitForResponse('**/api/v1/account/profile');
    await button(guest, name).click();
    expect((await written).ok()).toBe(true);
  }
  await guest.keyboard.press('Escape');
  await expect(guest.locator('html')).toHaveAttribute('data-theme', 'dark');
  await enter(guest, 'More document tools');
  await enter(guest, 'Comments');
  await expect(dialog(guest).locator('.thread-filter')).toBeVisible();
  await dialog(guest).getByLabel('Comment on', { exact: true }).selectOption({ label: renamed });
  await expect(dialog(guest).locator('.thread-entry')).toHaveCount(2);
  expect(await dialog(guest).evaluate((el) => el.scrollWidth <= el.clientWidth)).toBe(true);
  await shot(guest, 'mobile');
  await enter(dialog(guest), 'Go to property');
  await expect(active(guest)).toContainText('별관 전시실');
  step('열 읽기 전용과 숨김에서 초안·대화·개수 및 보류한 응답 폐기');
  await scope('readOnly');
  await expect(guest.locator('.doc-property').filter({ hasText: renamed })).toContainText(
    'Read only',
  );
  await enter(guest, 'Property comments · ' + renamed);
  await expect(dialog(guest).getByText('Read only')).toBeVisible();
  await expect(dialog(guest).locator('textarea')).toHaveCount(0);
  await expect(button(dialog(guest), 'Reply')).toHaveCount(0);
  await close(guest);
  await scope('inherit');
  await expect(guest.locator('.doc-property').filter({ hasText: renamed })).not.toContainText(
    'Read only',
  );
  await enter(guest, 'Comments');
  await expect(dialog(guest).locator('.thread-filter')).toBeVisible();
  await dialog(guest).getByLabel('Comment on', { exact: true }).selectOption({ label: renamed });
  await dialog(guest).getByLabel('Write a comment').fill('보류할 문구');
  let held;
  await guest.route(
    '**/threads?*',
    async (route) => {
      const response = await route.fetch();
      held = () => route.fulfill({ response });
    },
    { times: 1 },
  );
  await expect.poll(() => !!held).toBe(true);
  await scope('hidden');
  await expect(guest.locator('body')).not.toContainText(renamed);
  await held();
  await expect(guest.locator('body')).not.toContainText(
    /휠체어|동쪽 출입구|별관 전시실|보류할 문구/,
  );
  if (!(await dialog(guest).isVisible())) await enter(guest, 'Comments');
  await expect(button(guest, 'Open · 0')).toBeVisible();
  await expect(dialog(guest).getByLabel('Comment on', { exact: true })).not.toContainText(renamed);
  await close(guest);
  step('삭제한 속성은 소유자에게만 기록으로 보이며 다시 만든 같은 이름과 구분');
  await press(renamed);
  await enter(dialog(), '속성 삭제');
  await submit('삭제 확인');
  await field('보기 형식').selectOption('feed');
  await enter(owner, title + ' · 댓글');
  await expect(dialog().getByText('속성 삭제됨 · 기록')).toBeVisible();
  await expect(dialog().locator('.thread').getByRole('button')).toHaveCount(0);
  await close(owner);
  await field('보기 형식').selectOption('table');
  await press('속성 추가');
  await dialog().getByLabel('속성 이름').fill(renamed);
  await submit('저장');
  await enter(guest, 'Property comments · ' + renamed);
  await expect(button(guest, 'Open · 0')).toBeVisible();
  await expect(dialog(guest)).not.toContainText(body);
}
