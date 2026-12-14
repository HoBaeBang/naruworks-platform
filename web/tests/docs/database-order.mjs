import { expect } from '@playwright/test';

export async function databaseOrder(page, editor, address, step) {
  const saved = (tab = page) => expect(tab.locator('output')).toHaveText('저장됨');
  const button = (name, tab = page) => tab.getByRole('button', { name, exact: true });
  const dialog = (tab = page) => tab.getByRole('dialog');
  const modal = dialog();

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

    await save();
  };
  const row = async (name) => {
    await button('행 추가').click();
    await modal.getByLabel('행 제목').fill(name);
    await button('행 추가', modal).click();
    await expect(modal).toHaveCount(0);
    await saved();
  };
  step('원본 표와 모바일 행 상세 준비');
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
  await add('text', '공연장');
  await expect(button('속성 순서')).toHaveCount(0);
  await add('number', '좌석 수');
  await add('checkbox', '예약');
  await page.getByRole('button', { name: /봄 음악회 · 공연장 ·/ }).click();
  await modal.getByLabel('공연장').fill('소극장');
  await save();
  await editor.setViewportSize({ width: 390, height: 820 });
  await editor.goto(source);
  await saved(editor);
  await editor.getByRole('table').getByRole('link').click();
  await saved(editor);

  const other = dialog(editor);
  const verify = async (names) => {
    await expect(page.getByRole('columnheader')).toHaveText(['제목', ...names]);
    await expect(editor.locator('.db-panel dt')).toHaveText(names);
    await expect(page.locator('.db-panel td').nth(names.indexOf('공연장') + 1)).toHaveText('소극장');
    await expect(editor.locator('.db-panel dd').nth(names.indexOf('공연장'))).toHaveText('소극장');
  };
  await verify(['공연장', '좌석 수', '예약']);
  step('표에서 키보드로 끝으로 이동, 응답 유실 후 같은 요청으로 재시도');
  await button('속성 순서').press('Enter');
  await expect(button('순서 저장', modal)).toBeDisabled();
  const target = modal.getByLabel('이동할 속성');
  await expect(target.locator('option')).toHaveText(['공연장', '좌석 수', '예약']);
  await target.press('Tab');
  await expect(modal.getByLabel('제목 다음 순서')).toBeFocused();
  await page.keyboard.press('3');
  await expect(modal.getByRole('listitem')).toHaveText(['좌석 수', '예약', '공연장']);
  const requests = [];
  await page.route('**/blocks', async (route) => {
    requests.push(route.request().postDataJSON().changeId);
    if (requests.length === 1) {
      expect((await route.fetch()).ok()).toBe(true);
      await route.abort('failed');
    } else await route.continue();
  });
  await button('순서 저장', modal).press('Enter');
  await expect(modal).toHaveCount(0);
  await page.unroute('**/blocks');
  expect(requests.length === 2 && requests[0] === requests[1]).toBe(true);
  await saved();
  await verify(['좌석 수', '예약', '공연장']);
  await shot('table', page.locator('.db-panel'));

  step('모바일 행 상세에서 이동하고 다른 기기의 오래된 요청 차단');
  await button('속성 순서').click();
  await modal.getByLabel('제목 다음 순서').selectOption('1');
  await button('속성 순서', editor).click();
  await other.getByLabel('이동할 속성').selectOption({ label: '예약' });
  await other.getByLabel('제목 다음 순서').selectOption('0');
  await expect(other.getByRole('listitem')).toHaveText(['예약', '좌석 수', '공연장']);
  await shot('mobile', other);
  await button('순서 저장', other).click();
  await expect(other).toHaveCount(0);
  await saved(editor);
  await expect(button('최신 순서 확인', modal)).toBeEnabled();
  await expect(button('순서 저장', modal)).toBeDisabled();
  await button('최신 순서 확인', modal).click();
  await expect(modal.getByRole('listitem')).toHaveText(['예약', '좌석 수', '공연장']);
  await button('취소', modal).click();
  await verify(['예약', '좌석 수', '공연장']);
  await page.reload();
  await editor.reload();
  await saved();
  await saved(editor);
  await verify(['예약', '좌석 수', '공연장']);
  expect(await editor.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);

  step('구조 잠금과 열 숨김 시 편집창 폐기');
  await button('속성 순서', editor).click();
  await other.getByLabel('제목 다음 순서').selectOption('2');
  for (const action of ['구조 잠금', '구조 잠금 해제']) {
    await button(action).click();
    await button(action, modal).click();
    await expect(modal).toHaveCount(0);
    await saved();
    if (action === '구조 잠금') {
      await expect(other).toHaveCount(0);
      await expect(button('속성 순서', editor)).toHaveCount(0);
      await expect(button('속성 순서')).toHaveCount(0);
    }
  }
  await button('속성 순서', editor).click();
  await button('열 권한').click();
  await modal.getByLabel('대상 열').selectOption({ label: '좌석 수' });
  await modal.getByLabel('열 접근 범위').selectOption('hidden');
  await button('열 권한 저장', modal).click();
  await expect(editor.getByText(/열 권한이 적용되어 있습니다/)).toBeVisible();
  await expect(other).toHaveCount(0);
  await expect(button('속성 순서', editor)).toHaveCount(0);
  await expect(editor.locator('.db-panel dt')).toHaveText(['예약', '공연장']);
  await expect(page.getByRole('columnheader')).toHaveText(['제목', '예약', '좌석 수', '공연장']);
}
