import { expect } from '@playwright/test';
import { whileCheckingAccess, viewControls } from './database-views.mjs';

export async function databaseMap(page, mobile, address, step) {
  const { source, host, saved, dialog, panel, views, table, press, submit, field, search, select,
    settings, add, open, shot, saveAs } = viewControls(page);
  const layout = (kind, tab = page) => field('보기 형식', tab).selectOption(kind);
  const map = (tab = page) => tab.locator('.db-map');
  const stage = (tab = page) => map(tab).locator('.db-map-stage');
  const pin = (tab = page) => map(tab).locator('.db-map-pin');
  const button = (name, scope) => scope.getByRole('button', { name, exact: true });
  const capture = async (tab, name) => {
    await tab.locator('.db-views').evaluate(el => el.scrollIntoView({ block: 'start' }));
    await shot(tab, name);
  };
  const fill = async (latitude, longitude, tab = page) => {
    await dialog(tab).getByLabel('위도').fill(latitude);
    await dialog(tab).getByLabel('경도').fill(longitude);
  };
  let external = false;
  for (const tab of [page, mobile]) {
    await tab.route(/^https?:/, route => {
      if (new URL(route.request().url()).origin === new URL(address).origin) return route.continue();
      external = true;
      return route.abort();
    });
  }
  await page.setViewportSize({ width: 1360, height: 980 });
  await mobile.setViewportSize({ width: 390, height: 830 });
  step('인라인 지도 전환과 위치·장소 열');
  await page.goto(address);
  await saved();
  await add(host);
  await add(source);
  await layout('map');
  await expect(views()).toContainText('원본에서 위치나 장소 속성을 추가해 주세요.');
  await layout('table');
  for (const [kind, name] of [['location', '집결 지점'], ['place', '전시장']]) {
    await press('속성 추가', page, panel());
    await dialog().getByLabel('속성 유형').selectOption(kind);
    await dialog().getByLabel('속성 이름', { exact: true }).fill(name);
    await submit('저장');
  }
  for (const [title, venue, lat, lon] of [
    ['개막전', '서울, 본관', '37.57', '126.98'], ['초대전', '서울, 별관', '37.57', '126.98'],
    ['교류전', '부산', '35.17', '129.07'], ['종료전', '제주', '33.5', '126.53'],
    ['기획전', '인천'], ['정기전'],
  ]) {
    await press('행 추가', page, panel());
    await dialog().getByLabel('행 제목').fill(title);
    await submit('행 추가');
    if (venue) {
      await press(title + ' · 전시장 · 비어 있음');
      await dialog().getByLabel('장소명').fill(venue);
      if (lat) await fill(lat, lon);
      await submit('저장');
    }
  }
  await layout('map');
  await expect(map()).toContainText('좌표가 있는 행이 없습니다.');
  await field('핀 기준').selectOption({ label: '전시장' });
  await expect(map()).toContainText('핀 4 · 미지정 2');
  await expect(map()).toContainText('인천 · 좌표 없음');
  await expect(pin()).toHaveCount(3);
  await press('핀 묶음 · 2');
  const detail = map().locator('.db-map-detail');
  await expect(detail.getByRole('link')).toHaveText(['개막전', '초대전']);
  await expect(detail).toBeFocused();
  await press('핀 닫기');
  await search().fill('서울');
  await expect(map()).toContainText('핀 2 · 미지정 0');
  await saveAs('서울 지도', false);
  await search().fill('');
  await settings();
  await press('필터 추가', page, views());
  await field('필터 1 속성').selectOption({ label: '전시장' });
  await field('필터 1 기준').selectOption('present');
  await expect(map()).toContainText('핀 4 · 미지정 1');
  await saveAs('전시 지도', true);
  step('공용·개인 재열기, 겹친 핀과 행 이동');
  const url = await open(source);
  await page.reload();
  await saved();
  await press('핀 묶음 · 2');
  await capture(page, 'map');
  await detail.getByRole('link', { name: '초대전' }).press('Enter');
  await expect(page.locator('.doc-page-title')).toHaveText('초대전');
  await open(source);
  await select('개인 · 서울 지도');
  await expect(search()).toHaveValue('서울');
  await select('공용 · 전시 지도');
  await mobile.goto(url);
  await saved(mobile);
  await expect(views(mobile)).not.toContainText('서울 지도');
  await select('공용 · 전시 지도', mobile);
  await expect(pin(mobile)).toHaveCount(3);
  step('키보드·터치 이동과 지도 중심 좌표, 원본 동기화');
  const key = map(mobile).locator('.db-map-key');
  const initial = await key.textContent();
  await stage(mobile).tap({ position: { x: 42, y: 65 } });
  await expect(key).not.toHaveText(initial);
  await stage(mobile).press('Home');
  await expect(key).toHaveText(initial);
  await stage(mobile).press('=');
  await stage(mobile).press('ArrowUp');
  await expect(key).not.toHaveText(initial);
  await press('기획전 · 중심에 핀 지정', mobile);
  await expect(dialog(mobile).getByLabel('장소명')).toHaveValue('인천');
  await expect(dialog(mobile).getByLabel('위도')).not.toHaveValue('');
  await expect(dialog(mobile).getByLabel('경도')).not.toHaveValue('');
  await fill('37.46', '126.7', mobile);
  await submit('저장', mobile);
  await expect(map()).toContainText('인천 · 37.46, 126.7');
  await select('기본 표');
  await expect(table()).toContainText('인천 · 37.46, 126.7');
  await select('공용 · 전시 지도');
  await open(host);
  await press('원본 연결');
  const picker = dialog().getByLabel('연결할 원본');
  await picker.selectOption(await picker.locator('option').filter({ hasText: source }).getAttribute('value'));
  await submit('원본 연결');
  await press('교류전 · 위치 편집');
  await fill('35.18', '129.08');
  await submit('저장');
  await expect(map(mobile)).toContainText('부산 · 35.18, 129.08');
  step('구조 잠금과 페이지 잠금');
  await open(source);
  await press('구조 잠금');
  await submit('구조 잠금');
  await settings();
  await expect(button('보기 편집', views())).toHaveCount(0);
  await expect(button('교류전 · 위치 편집', map())).toBeEnabled();
  await expect(panel(mobile)).toContainText('DB 구조 잠김');
  await expect(button('초대전 · 위치 편집', map(mobile))).toBeEnabled();
  await press('구조 잠금 해제');
  await submit('구조 잠금 해제');
  await expect(panel(mobile)).not.toContainText('DB 구조 잠김');
  step('페이지 잠금으로 두 기기의 지도 편집을 막고 열린 창도 읽기 전용으로 전환');
  await press('초대전 · 위치 편집', mobile);
  await expect(dialog(mobile).getByLabel('장소명')).toHaveValue('서울, 별관');
  await press('페이지 관리');
  await press('페이지 잠금');
  await button('페이지 잠금', dialog()).click();
  await expect(dialog(mobile).getByLabel('장소명')).toBeDisabled();
  await expect(button('저장', dialog(mobile))).toBeDisabled();
  await mobile.keyboard.press('Escape');
  await expect(dialog(mobile)).toHaveCount(0);
  // 잠금 전에도 같은 장소와 '저장됨'이 보인다. 두 기기가 잠금을 반영한 뒤에만 해제한다.
  for (const tab of [page, mobile]) {
    await expect(tab.locator('output')).toHaveText('보기 전용');
    await expect(map(tab)).toContainText('서울, 별관');
    await expect(map(tab).getByRole('button', { name: /위치 편집|중심에 핀 지정/ })).toHaveCount(0);
  }
  step('잠금 해제 후 두 기기 모두 해당 장소의 편집 버튼 복구');
  await button('잠금 해제', page).click();
  await button('잠금 해제', dialog()).click();
  for (const tab of [page, mobile]) {
    await saved(tab);
    await expect(button('초대전 · 위치 편집', map(tab))).toBeEnabled();
  }
  step('행 권한 회수 시 지도와 열린 편집창 제거');
  await expect(map(mobile)).toContainText('서울, 별관');
  await press('초대전 · 위치 편집', mobile);
  const venue = dialog(mobile).getByLabel('장소명');
  await expect(venue).toHaveValue('서울, 별관');
  await expect(venue).toBeEditable();
  await venue.fill('장소명 초안');
  await expect(venue).toHaveValue('장소명 초안');
  await press('행 권한');
  await dialog().getByLabel('대상 행').selectOption({ label: '2 · 초대전' });
  await dialog().getByLabel('행 접근 범위').selectOption('hidden');
  await whileCheckingAccess(mobile, () => submit('행 권한 저장'), async () => {
    await expect(mobile.locator('body')).toHaveClass(/doc-checking-row/);
    await expect(map(mobile)).toHaveCount(0);
    await expect(mobile.locator('body')).not.toContainText(/서울, 별관|전시 지도/);
    await expect(mobile.locator('input[value="장소명 초안"]')).toHaveCount(0);
  });
  await expect(dialog(mobile)).toHaveCount(0);
  await expect(table(mobile).getByRole('link')).toHaveCount(5);
  await expect(panel(mobile)).not.toContainText(/초대전|별관|전시 지도/);
  await layout('map', mobile);
  await field('핀 기준', mobile).selectOption({ label: '전시장' });
  await expect(map(mobile)).toContainText('핀 4 · 미지정 1');
  step('영문 모바일 다크 모드');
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
  await expect(map(mobile)).toContainText('Pinned 4 · Unpinned 1');
  expect(await mobile.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await mobile.keyboard.press('Escape');
  await expect(button('Dark', mobile)).toHaveCount(0);
  await capture(mobile, 'mobile');
  step('제한된 행과 열은 핀을 열어도 읽기 전용');
  const reopenMap = async () => {
    await expect(mobile.locator('.db-panel table a')).toHaveCount(5);
    await mobile.getByLabel('View layout', { exact: true }).selectOption('map');
    await mobile.getByLabel('Pin property', { exact: true }).selectOption({ label: '전시장' });
  };
  await press('행 권한');
  await dialog().getByLabel('대상 행').selectOption({ label: '1 · 개막전' });
  await dialog().getByLabel('행 접근 범위').selectOption('readOnly');
  await submit('행 권한 저장');
  await reopenMap();
  await button('개막전 · Locate pin', map(mobile)).click();
  await expect(map(mobile).locator('.db-map-detail')).toContainText('Read only');
  await expect(button('개막전 · Edit location', map(mobile))).toHaveCount(0);
  await expect(button('교류전 · Edit location', map(mobile))).toBeEnabled();
  await press('열 권한');
  await dialog().getByLabel('대상 열').selectOption({ label: '전시장' });
  await dialog().getByLabel('열 접근 범위').selectOption('readOnly');
  await submit('열 권한 저장');
  await reopenMap();
  await expect(map(mobile).getByRole('button', { name: /Edit location|Pin at center/ })).toHaveCount(0);
  step('열 숨김과 삭제 후 핀 기준 재선택');
  await press('열 권한');
  await dialog().getByLabel('대상 열').selectOption({ label: '전시장' });
  await dialog().getByLabel('열 접근 범위').selectOption('hidden');
  await submit('열 권한 저장');
  await expect(mobile.locator('.db-panel table a')).toHaveCount(5);
  await mobile.getByLabel('View layout', { exact: true }).selectOption('map');
  await expect(map(mobile)).toContainText('No rows with coordinates.');
  await expect(mobile.locator('.db-panel')).not.toContainText(/전시장|129.08|본관/);
  await select('기본 표');
  await press('전시장', page, table());
  await press('속성 삭제', page, dialog());
  await submit('삭제 확인');
  await select('공용 · 전시 지도');
  await expect(map()).toHaveCount(0);
  await expect(views()).toContainText('핀 기준을 다시 선택해 주세요.');
  await settings();
  await expect(button('보기 편집', views())).toBeDisabled();
  await field('핀 기준').selectOption({ label: '집결 지점' });
  await expect(map()).toContainText('좌표가 있는 행이 없습니다.');
  step('위치 열의 날짜변경선과 영점, 극점, 값 지우기');
  for (const [title, lat, lon] of [['개막전', '0', '-180'], ['초대전', '0', '180'], ['교류전', '90', '0']]) {
    await press(title + ' · 위치 편집');
    await fill(lat, lon);
    await submit('저장');
  }
  await expect(pin()).toHaveCount(2);
  await press('핀 묶음 · 2');
  await expect(detail).toContainText('0, -180');
  await expect(detail).toContainText('0, 180');
  await press('초대전 · 위치 편집', page, detail);
  await submit('값 지우기');
  await expect(map()).toContainText('핀 2 · 미지정 4');
  await expect(map()).not.toContainText('0, 180');
  expect(external).toBe(false);
}
