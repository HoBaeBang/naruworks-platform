import { expect } from '@playwright/test';

export async function layout(page, address, step, reader) {
  const saved = () => expect(page.locator('output')).toHaveText('저장됨', { timeout: 10000 });
  const btn = (name) => page.getByRole('button', { name, exact: true });
  const tab = (name, host = page) => host.getByRole('tab', { name, exact: true });
  const edit = async (name, value) => {
    await page.getByRole('textbox', { name, exact: true }).fill(value);
    await page.getByRole('textbox', { name, exact: true }).press('Enter');
    await saved();
  };
  const fill = async (el, text) => {
    await el.fill(text);
    await saved();
  };
  const command = async (index, name) => {
    await page
      .locator('.doc-body > .doc-block[data-kind=paragraph] .block-handle')
      .nth(index)
      .click();
    await page.getByRole('menuitem', { name, exact: true }).click();
    await saved();
  };
  const shot = async (name) => {
    if (process.env.LAYOUT_SHOTS)
      await page.screenshot({
        path: process.env.LAYOUT_SHOTS + '/' + name + '.png',
        fullPage: true,
      });
  };
  const columns = page.locator('.columns .layout-panel');
  const body = page.locator('[role=tabpanel]:visible .ProseMirror:visible');
  step('기존 본문으로 다단 만들기');
  await page.setViewportSize({ width: 1280, height: 840 });
  await page.goto(address);
  await saved();
  await page.getByRole('textbox', { name: '문서 제목' }).fill('북촌 전시 · 첫날 운영 안내');
  await btn('제목 저장').click();
  await expect(btn('제목 저장')).toHaveCount(0);
  await fill(
    page.locator('.ProseMirror').first(),
    '오전 9시, 안뜰에서 만나 작품 위치와 조명을 확인합니다.',
  );
  await command(0, '다단 배치');
  await expect(columns).toHaveCount(2);
  await fill(
    columns.last().locator('.ProseMirror:visible'),
    '오전 11시, 입구에서 초대장을 확인하고 도록을 나눕니다.',
  );
  await btn('다단 관리').click();
  await edit('단 1 이름', '설치팀');
  await btn('다단 관리').click();
  await edit('단 2 이름', '안내팀');
  step('탭 전환과 본문 편집');
  await command(0, '탭 묶음');
  await btn('탭 관리').click();
  await edit('탭 1 이름', '관람 동선');
  await btn('탭 관리').click();
  await edit('탭 2 이름', '작가와의 대화');
  await fill(body, '한옥 대문에서 시작해 안채와 사랑채를 지나 뒤뜰로 나갑니다.');
  await tab('관람 동선').press('ArrowRight');
  await expect(tab('작가와의 대화')).toBeFocused();
  await fill(body, '오후 3시, 사랑채 마루에 방석 12개를 준비합니다.');
  await tab('작가와의 대화').press('Home');
  await expect(body).toContainText('한옥 대문');
  step('응답 유실과 동일 명령 재전송');
  const attempts = [];
  await page.route('**/blocks', async (route) => {
    attempts.push(route.request().postDataJSON().changeId);
    if (attempts.length === 1) {
      await route.fetch();
      await route.abort();
    } else await route.continue();
  });
  await btn('탭 추가').click();
  await saved();
  expect(attempts).toHaveLength(2);
  expect(attempts[0]).toBe(attempts[1]);
  await page.unroute('**/blocks');
  await btn('탭 관리').click();
  await edit('탭 3 이름', '마감 점검');
  await fill(body, '오후 6시, 작품별 상태를 기록하고 창문을 닫습니다.');
  await btn('탭 관리').click();
  await btn('마감 점검 왼쪽 이동').click();
  await saved();
  await expect(page.getByRole('tab')).toHaveText(['관람 동선', '마감 점검', '작가와의 대화']);
  await expect(body).toContainText('오후 6시');
  step('보기 전용 기기와 독립적인 탭 선택');
  const guest = await reader();
  await expect(guest.locator('.block-handle')).toHaveCount(0);
  await expect(guest.getByRole('button', { name: '탭 관리' })).toHaveCount(0);
  await tab('관람 동선', guest).press('End');
  await expect(guest.getByRole('tabpanel')).toContainText('오후 3시');
  await expect(body).toContainText('오후 6시');
  await tab('작가와의 대화').click();
  await fill(body, '오후 3시, 사랑채 마루에 방석 16개를 준비합니다.');
  await expect(guest.getByRole('tabpanel')).toContainText('16개');
  await guest.close();
  await page.reload();
  await saved();
  await expect(body).toContainText('한옥 대문');
  await shot('desktop');
  step('단과 탭의 순서, 병합과 실행 취소');
  await btn('다단 관리').click();
  await btn('안내팀 왼쪽 이동').click();
  await saved();
  await expect(columns.first()).toContainText('오전 11시');
  await btn('단 추가').click();
  await saved();
  await fill(columns.last().locator('.ProseMirror:visible'), '안뜰에 안내판을 세웁니다.');
  await btn('다단 관리').click();
  await btn('3 삭제 후 이웃에 본문 합치기').click();
  await saved();
  await expect(columns.last()).toContainText('안내판');
  await btn('탭 관리').click();
  await btn('마감 점검 삭제 후 이웃에 본문 합치기').click();
  await saved();
  await expect(page.getByRole('tabpanel')).toContainText('오후 6시');
  await btn('실행 취소').click();
  await saved();
  await expect(tab('마감 점검')).toBeVisible();
  await btn('탭 관리').click();
  await btn('묶음 해제').click();
  await saved();
  await expect(page.getByRole('tab')).toHaveCount(0);
  await expect(page.locator('.doc-body')).toContainText('방석 16개');
  await btn('실행 취소').click();
  await saved();
  await expect(tab('마감 점검')).toBeVisible();
  step('탭 묶음 복제와 사본 본문 독립성');
  await btn('탭 관리').click();
  await btn('묶음 복제').click();
  await saved();
  await expect(page.getByRole('tablist')).toHaveCount(2);
  await fill(body.last(), '사본 내용');
  await expect(body.first()).toContainText('한옥 대문');
  await btn('실행 취소').click();
  await saved();
  await btn('실행 취소').click();
  await saved();
  await expect(page.getByRole('tablist')).toHaveCount(1);
  step('두 기기에서 같은 순번의 탭 이름 변경과 순서 이동이 경합');
  const device = await page
    .context()
    .browser()
    .newContext({ locale: 'ko-KR', storageState: await page.context().storageState() });
  const other = await device.newPage();
  await other.goto(address);
  await expect(other.locator('output')).toHaveText('저장됨');
  let pending;
  await page.route('**/blocks', (route) => {
    pending = route;
  });
  await btn('탭 관리').click();
  await btn('마감 점검 오른쪽 이동').click();
  await expect.poll(() => !!pending).toBe(true);
  await other.getByRole('button', { name: '탭 관리' }).click();
  const name = other.getByRole('textbox', { name: '탭 2 이름' });
  await name.fill('마감 확인');
  await name.press('Enter');
  await expect(other.locator('output')).toHaveText('저장됨');
  const res = await pending.fetch();
  expect(res.status()).toBe(409);
  await pending.fulfill({ response: res });
  await page.unroute('**/blocks');
  await saved();
  await expect(page.locator('.history-notice')).toContainText('다른 변경이 먼저 저장');
  await expect(page.getByRole('tab')).toHaveText(['관람 동선', '마감 확인', '작가와의 대화']);
  await device.close();
  step('모바일 재열기와 영어 다크 모드');
  await page.setViewportSize({ width: 390, height: 844 });
  await btn('회원 메뉴').click();
  await btn('어둡게').click();
  await btn('EN').click();
  await expect(page.locator('output')).toHaveText('Saved');
  await page.reload();
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
  await expect(btn('Manage tabs')).toBeVisible();
  await tab('마감 확인').click();
  await expect(body).toContainText('오후 6시');
  const first = await columns.first().boundingBox();
  const second = await columns.last().boundingBox();
  expect(second.y).toBeGreaterThanOrEqual(first.y + first.height);
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await shot('mobile');
}
