import { expect } from '@playwright/test';
import { viewControls } from './database-views.mjs';

export async function chartCreator(page, mobile, address, step) {
  const {
    source,
    host,
    saved,
    dialog,
    panel,
    views,
    press,
    submit,
    field,
    search,
    select,
    settings,
    add,
    open,
    shot,
  } = viewControls(page);
  const button = (name, tab = page) => tab.getByRole('button', { name, exact: true });
  const create = (tab = page) => press('차트 만들기', tab, views(tab));
  const total = (tab = page) => dialog(tab).locator('tfoot td').first();
  const option = (name) => dialog().getByLabel(name).locator('option:checked');
  const name = dialog().getByLabel('보기 이름');
  const kind = (label) => dialog().getByRole('radio', { name: label });
  const visibility = dialog().getByLabel('공유 범위');
  await page.setViewportSize({ width: 1420, height: 1000 });
  await mobile.setViewportSize({ width: 390, height: 844 });
  step('시작 문서의 상태별 예상 시간과 키보드 조작');
  await page.goto(new URL('/docs', address).href);
  await button('도움말 · 나루닥스 시작하기').click();
  await button('새 사본 만들기').click();
  await saved();
  await page.locator('.db-panel').evaluate((el) => el.scrollIntoView({ block: 'center' }));
  await shot(page, 'entry');
  await press('차트 만들기');
  await expect(option('그룹 기준')).toHaveText('상태');
  await expect(option('표시할 값')).toHaveText('예상 시간');
  await expect(option('계산 방법')).toHaveText('합계');
  await expect(total()).toHaveText('7');
  await expect(visibility).toHaveValue('private');
  await shot(page, 'preview');
  await kind('막대 차트').press('ArrowRight');
  await expect(kind('선 차트')).toBeChecked();
  await expect(dialog().locator('figure[data-chart="line"]')).toBeVisible();
  await dialog().getByLabel('계산 방법').selectOption('max');
  await expect(total()).toHaveText('4');
  await kind('도넛 차트').check();
  await expect(dialog().locator('.db-ring circle')).toHaveCount(3);
  await kind('숫자 차트').check();
  await expect(dialog().locator('figure strong')).toHaveText('전체 · 4');
  await page.keyboard.press('Escape');
  await expect(button('차트 만들기')).toBeFocused();
  await expect(page.locator('.db-panel figure')).toHaveCount(0);

  step('인라인 빈 표, 숫자 없는 표의 행 수, 기본 이름과 개인 저장');
  await page.goto(address);
  await saved();
  await add(host);
  await add(source);
  await create();
  await expect(dialog()).toContainText('표에 행을 추가');
  await expect(option('표시할 값')).toHaveText('행 수');
  await dialog().getByText('취소', { exact: true }).click();
  for (const item of ['전시 A', '전시 B', '준비']) {
    await press('행 추가', page, panel());
    await dialog().getByLabel('행 제목').fill(item);
    await submit('행 추가');
  }
  await create();
  await expect(total()).toHaveText('3');
  await expect(name).toHaveValue('막대 차트');
  step('저장 거절 후 초안 유지와 중복 제출 차단');
  await page.route(
    '**/blocks',
    (route) =>
      route.fulfill({
        status: 422,
        json: { code: 'INVALID_DATABASE_VIEW', message: '보기 저장 실패' },
      }),
    { times: 1 },
  );
  await button('차트 저장').click();
  await expect(dialog().getByRole('alert')).toContainText('다시 시도');
  await expect(name).toHaveValue('막대 차트');
  await saved();
  let writes = 0;
  const track = (request) => {
    if (request.url().endsWith('/blocks')) writes++;
  };
  page.on('request', track);
  await button('차트 저장').evaluate((el) => {
    el.click();
    el.click();
  });
  await expect(dialog()).toHaveCount(0);
  page.off('request', track);
  expect(writes).toBe(1);
  await expect(field('보기 선택').locator('option:checked')).toHaveText('개인 · 막대 차트');
  await create();
  await expect(name).toHaveValue('막대 차트 2');
  await name.fill('막대 차트');
  await expect(button('차트 저장')).toBeDisabled();
  await expect(dialog().getByRole('alert')).toContainText('같은 이름');
  await page.keyboard.press('Escape');
  await page.reload();
  await saved();
  await expect(panel().locator('figure')).toBeVisible();
  const url = await open(source);
  await mobile.goto(url);
  await saved(mobile);
  await expect(views(mobile)).not.toContainText('개인 · 막대 차트');
  step('검색·필터·정렬 초안 유지와 공용 저장 전후 대조');
  await select('기본 표');
  await settings();
  await press('필터 추가');
  await field('필터 1 값').fill('전시');
  await press('정렬 추가');
  await field('정렬 1 기준').selectOption('desc');
  await search().fill(' A');
  await create();
  await expect(total()).toHaveText('1');
  await visibility.selectOption('shared');
  await expect(total()).toHaveText('2');
  await expect(dialog().locator('tbody th')).toHaveText([/전시 B/, /전시 A/]);
  await page.keyboard.press('Escape');
  await expect(search()).toHaveValue(' A');
  await expect(field('필터 1 값')).toHaveValue('전시');
  await create();
  await visibility.selectOption('shared');
  await name.fill('전시별 건수');
  await submit('차트 저장');
  await expect(search()).toHaveValue('');
  await expect(panel().locator('tfoot td').first()).toHaveText('2');
  await select('공용 · 전시별 건수', mobile);
  await expect(panel(mobile).locator('tfoot td').first()).toHaveText('2');

  step('연결 원본과 구조 잠금 중 개인 저장');
  await open(host);
  await press('원본 연결');
  const picker = dialog().getByLabel('연결할 원본');
  await picker.selectOption(
    await picker.locator('option').filter({ hasText: source }).getAttribute('value'),
  );
  await submit('원본 연결');
  await create();
  await expect(total()).toHaveText('2');
  await page.keyboard.press('Escape');
  await open(source);
  await create(mobile);
  await press('구조 잠금');
  await submit('구조 잠금');
  await expect(dialog(mobile)).toHaveCount(0);
  await create();
  await expect(visibility).toHaveCount(0);
  await name.fill('잠금 중 개인 보기');
  await submit('차트 저장');
  await press('구조 잠금 해제');
  await submit('구조 잠금 해제');
  step('읽기 전용 임시 적용 후 재열기');
  await press('페이지 관리');
  await press('페이지 잠금');
  await button('페이지 잠금', dialog()).click();
  await expect(page.locator('output')).toHaveText('보기 전용');
  await button('차트 만들기').click();
  await expect(name).toHaveCount(0);
  await kind('숫자 차트').check();
  await button('이 화면에 적용').click();
  await expect(panel().locator('figure[data-chart="number"]')).toBeVisible();
  await page.reload();
  await expect(page.locator('output')).toHaveText('보기 전용');
  await expect(panel().locator('figure[data-chart="bar"]')).toBeVisible();
  await button('잠금 해제').click();
  await button('잠금 해제', dialog()).click();
  await saved();
  step('행 접근 확인 중 미리보기·이름 제거');
  await saved(mobile);
  await create(mobile);
  await dialog(mobile).getByLabel('보기 이름').fill('민감한 초안');
  await press('행 권한');
  await dialog().getByLabel('대상 행').selectOption({ label: '1 · 전시 A' });
  await dialog().getByLabel('행 접근 범위').selectOption('hidden');
  await submit('행 권한 저장');
  await expect(dialog(mobile)).toHaveCount(0);
  await expect(mobile.locator('.db-panel table a')).toHaveCount(2);
  await expect(mobile.locator('body')).not.toContainText(/전시 A|민감한 초안/);
  step('영문 모바일 다크 모드와 제한된 행만 집계');
  await press('회원 메뉴', mobile);
  const html = mobile.locator('html');
  const english = button('EN', mobile);
  const profile = '**/api/v1/account/profile';
  // 문서 저장과 계정 설정 저장은 별개다. 언어 전환이 잠길 때까지 실제 테마 응답을 보류한다.
  await mobile.route(
    profile,
    async (route) => {
      const response = await route.fetch();
      await expect(english).toBeDisabled();
      await route.fulfill({ response });
    },
    { times: 1 },
  );
  const themeSaved = mobile.waitForResponse(profile);
  await press('어둡게', mobile);
  expect((await themeSaved).ok()).toBe(true);
  await expect(html).toHaveAttribute('data-theme', 'dark');
  await expect(button('어둡게', mobile)).toHaveAttribute('aria-pressed', 'true');
  await expect(english).toBeEnabled();
  const languageSaved = mobile.waitForResponse(profile);
  await press('EN', mobile);
  expect((await languageSaved).ok()).toBe(true);
  await expect(html).toHaveAttribute('lang', 'en');
  await expect(english).toHaveAttribute('aria-pressed', 'true');
  await expect(html).toHaveAttribute('data-theme', 'dark');
  await expect(mobile.locator('output')).toHaveText('Saved');
  await button('Create chart', mobile).click();
  await dialog(mobile).getByRole('radio', { name: 'Donut chart' }).check();
  await expect(total(mobile)).toHaveText('2');
  await expect(dialog(mobile)).not.toContainText('전시 A');
  expect(await dialog(mobile).evaluate((el) => el.scrollWidth <= el.clientWidth)).toBe(true);
  const ring = await dialog(mobile).locator('.db-ring').boundingBox();
  const actions = await dialog(mobile).locator('.drive-controls').boundingBox();
  expect(ring.y + ring.height).toBeLessThan(actions.y);
  await shot(mobile, 'mobile');
}
