import { expect } from '@playwright/test';

export async function find(page, address, step, reader) {
  const saved = () => expect(page.locator('output')).toHaveText('저장됨', { timeout: 10000 });
  const button = (name) => page.getByRole('button', { name, exact: true });
  const rows = page.locator('.ProseMirror');
  const panel = page.locator('.doc-find');
  const query = panel.getByLabel('찾을 내용');
  const replace = panel.getByLabel('바꿀 내용');
  const count = panel.locator('.find-count');
  const shot = async (name) => {
    if (process.env.FIND_SHOTS)
      await page.screenshot({ path: process.env.FIND_SHOTS + '/' + name + '.png', fullPage: true });
  };
  step('찾기 문서에 본문과 일반 표 준비');
  await page.setViewportSize({ width: 1280, height: 840 });
  await page.goto(address);
  await saved();
  await page.getByRole('textbox', { name: '문서 제목' }).fill('브랜드 워크숍 운영안');
  await button('제목 저장').click();
  await expect(button('제목 저장')).toHaveCount(0);
  await rows
    .first()
    .fill('오전 워크숍은 한강 회의실에서 시작합니다. 점심 후에도 한강 회의실에 모여 주세요.');
  await saved();
  await rows.last().focus();
  await page.keyboard.press('/');
  await page.getByRole('menuitem', { name: '일반 표', exact: true }).click();
  const dialog = page.getByRole('dialog', { name: '일반 표' });
  for (const [r, row] of [
    ['시간', '주제', '장소'],
    ['10:00', '브랜드 방향 논의', '한강 회의실'],
    ['14:00', '시안 검토', '한강 회의실'],
  ].entries()) {
    for (const [c, text] of row.entries())
      await dialog
        .getByRole('textbox', { name: r + 1 + '행 ' + (c + 1) + '열', exact: true })
        .fill(text);
  }
  await button('표 저장').click();
  await saved();
  await expect(page.getByRole('cell', { name: '한강 회의실', exact: true })).toHaveCount(2);
  step('단축키와 다음·이전 결과, 표까지 순환');
  await page.keyboard.press('Control+f');
  await query.fill('한강 회의실');
  await replace.fill('나루 회의실');
  await expect(count).toHaveText('1 / 4');
  await query.press('Enter');
  await expect(count).toHaveText('2 / 4');
  await shot('desktop');
  await query.press('Shift+Enter');
  await button('이전 결과').click();
  await expect(count).toHaveText('4 / 4');
  expect(await page.evaluate(() => [...CSS.highlights.get('docs-current')][0].toString())).toBe(
    '한강 회의실',
  );
  await page.setViewportSize({ width: 390, height: 844 });
  await shot('mobile');
  expect(await panel.evaluate((el) => el.scrollWidth <= el.clientWidth)).toBe(true);
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  step('보기 전용 찾기와 단건 교체');
  const guest = await reader();
  await guest.getByRole('button', { name: '문서에서 찾기' }).click();
  await guest.getByLabel('찾을 내용').fill('한강 회의실');
  await expect(guest.locator('.find-count')).toHaveText('1 / 4');
  await expect(guest.getByLabel('바꿀 내용')).toHaveCount(0);
  await button('바꾸기').click();
  await expect(panel).toContainText('1건을 바꿨습니다.');
  await saved();
  await expect(guest.locator('.find-count')).toHaveText('1 / 3');
  await expect(page.locator('td').last()).toHaveText('나루 회의실');
  step('모두 바꾸기와 한 번에 복원');
  await button('모두 바꾸기').click();
  await expect(count).toHaveText('결과 없음');
  await expect(panel).toContainText('3건을 바꿨습니다.');
  await saved();
  await expect(guest.locator('.find-count')).toHaveText('결과 없음');
  await button('문서 도구 더보기').click();
  await guest.close();
  await button('실행 취소').click();
  await saved();
  await expect(count).toHaveText('1 / 3');
  await button('다시 실행').click();
  await saved();
  await expect(count).toHaveText('결과 없음');
  await query.press('Escape');
  await expect(panel).toHaveCount(0);
  expect(await page.evaluate(() => CSS.highlights.has('docs-current'))).toBe(false);
  await page.reload();
  await saved();
  await expect(rows.first()).toContainText('나루 회의실');
  await expect(page.locator('td').last()).toHaveText('나루 회의실');
  await button('문서 도구 더보기').click();
  step('오래된 검색 결과를 다시 실행하지 않고 편집 재개');
  await button('찾기 및 바꾸기').click();
  await query.fill('나루');
  await replace.fill('한강');
  await page.route(
    '**/blocks',
    (route) => route.fulfill({ status: 409, json: { code: 'DOC_RESYNC_REQUIRED' } }),
    { times: 1 },
  );
  await button('모두 바꾸기').click();
  await expect(panel).toContainText('다른 변경이 먼저 저장');
  await saved();
  await expect(count).toHaveText('1 / 4');
  await button('찾기 닫기').click();
  await rows.first().fill('정상적으로 편집을 재개했습니다.');
  await saved();
  await page.setViewportSize({ width: 1280, height: 720 });
  step('원문 검색은 선택한 경우에만 허용');
  await page.locator('.block-handle').last().click();
  await page.getByRole('menuitem', { name: '아래에 추가' }).click();
  await saved();
  await rows.last().focus();
  await page.keyboard.press('/');
  await page.getByRole('menuitem', { name: '수식', exact: true }).click();
  await page.locator('.source-editor').getByRole('textbox', { name: '원문' }).fill('alpha + alpha');
  await button('원문 저장').click();
  await saved();
  await button('찾기 및 바꾸기').click();
  await query.fill('alpha');
  await expect(count).toHaveText('결과 없음');
  await panel.getByRole('checkbox').check();
  await expect(count).toHaveText('1 / 2');
  await expect(page.locator('.doc-source details pre')).toBeVisible();
  await replace.fill('beta');
  await button('모두 바꾸기').click();
  await saved();
  await expect(page.locator('.doc-source details pre')).toHaveText('beta + beta');
}
