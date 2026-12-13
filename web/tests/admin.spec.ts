import { expect, test, type Page } from '@playwright/test';
import { setup } from './session';

async function prepare(page: Page) {
  const api = await setup(page);
  api.admin = true;
  const writes: string[] = [];
  const members = [
    '김하늘',
    '이서준',
    '박여름',
    '윤지우',
    '정다인',
    ...Array.from({ length: 16 }, (_, i) => '회원 ' + (i + 6)),
  ].map((effectiveName, i) => ({
    memberId: String(i),
    effectiveName,
    email: '비공개',
    suspended: i === 2,
  }));
  const docs = { id: '2', slug: 'naru-docs', name: '나루닥스', visible: false, categoryId: 'a' };
  const items = [
    docs,
    { id: '1', slug: 'litpage', name: 'Litpage', visible: true, categoryId: 'a' },
  ];
  const categories = [
    { id: 'a', name: '문서', assignedServiceCount: 2 },
    { id: 'b', name: '저장소', assignedServiceCount: 1 },
    { id: 'c', name: '업무', assignedServiceCount: 0 },
  ];
  await page.route('**/api/v1/admin/**', async (route) => {
    const req = route.request();
    const path = req.url().split('/admin/')[1];
    if (req.method() === 'GET') {
      if (path.startsWith('members'))
        return route.fulfill({
          json: {
            items: path.endsWith('2') ? members.slice(20) : members.slice(0, 20),
            totalPages: 2,
            totalCount: 21,
          },
        });
      return route.fulfill({
        json: {
          items:
            path === 'categories'
              ? categories
              : path === 'service-assignments'
                ? [...items, { id: '3', name: '나루 드라이브', slug: 'drive', categoryId: 'b' }]
                : items,
        },
      });
    }
    if (req.headers()['x-csrf-token'] !== api.csrf) return route.fulfill({ status: 403, json: {} });
    writes.push(req.method() + ' ' + path);
    if (req.method() === 'DELETE') {
      categories.pop();
      return route.fulfill({ status: 204 });
    }
    const data = req.postDataJSON();
    if (path.startsWith('members/')) members[Number(path.split('/')[1])].suspended = data.suspended;
    if (path.endsWith('/visibility')) docs.visible = data.visible;
    if (path.endsWith('/category')) docs.categoryId = data.categoryId;
    if (data.name === '문서')
      return route.fulfill({ status: 409, json: { code: 'CATEGORY_NAME_CONFLICT' } });
    if (path === 'categories')
      categories.push({ id: 'd', name: data.name, assignedServiceCount: 0 });
    if (path === 'categories/d') categories[3].name = data.name;
    return route.fulfill({ json: {} });
  });
  return writes;
}
async function shot(page: Page, name: string) {
  if (process.env.NW_ADMIN_SHOTS)
    await page.screenshot({
      path: process.env.NW_ADMIN_SHOTS + '/' + name + '.png',
      fullPage: name !== 'members',
    });
}
test('일반 회원의 관리자 직접 진입은 관리 API를 호출하지 않고 홈으로 돌아간다', async ({
  page,
}) => {
  await setup(page);
  let called = false;
  page.on('request', (r) => {
    if (r.url().includes('/api/v1/admin/')) called = true;
  });
  await page.goto('/admin/services');
  await expect(page).toHaveURL('/');
  expect(called).toBe(false);
});
test('관리자는 회원 정지를 확인하거나 취소하고 해제와 페이지 이동을 할 수 있다', async ({
  page,
}) => {
  const writes = await prepare(page);
  await page.goto('/');
  await page.getByRole('button', { name: '회원 메뉴' }).click();
  await page.getByRole('link', { name: '관리', exact: true }).click();
  const row = page.getByRole('row').filter({ hasText: '김하늘' });
  await expect(row).toBeVisible();
  await expect(page.locator('tbody tr')).toHaveCount(20);
  await shot(page, 'members');
  await row.getByRole('button').click();
  await page.getByRole('button', { name: '취소' }).click();
  expect(writes).toHaveLength(0);
  await row.getByRole('button').click();
  await page.getByRole('button', { name: '회원 정지' }).click();
  await row.getByRole('button', { name: '정지 해제' }).click();
  await expect(row).toContainText('활동 중');
  expect(writes).toHaveLength(2);
  await page.getByRole('button', { name: '다음 쪽' }).click();
  await expect(page.getByText('2 / 2')).toBeVisible();
  await expect(page.locator('tbody tr')).toHaveCount(1);
});
test('서비스 공개와 숨김 전환, 좁은 화면 배치를 확인한다', async ({ page }) => {
  const writes = await prepare(page);
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/admin/services');
  const toggle = page.getByRole('switch', { name: '나루닥스' });
  await expect(toggle).not.toBeChecked();
  await shot(page, 'services');
  await toggle.click();
  await page.getByRole('button', { name: '서비스 노출' }).click();
  await expect(toggle).toBeChecked();
  await toggle.click();
  await page.getByRole('button', { name: '서비스 숨기기' }).click();
  await expect(toggle).not.toBeChecked();
  expect(writes).toHaveLength(2);
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
});
test('배정된 카테고리 삭제와 중복 이름을 차단하고 추가·수정·삭제와 배정 변경을 처리한다', async ({
  page,
}) => {
  const writes = await prepare(page);
  await page.goto('/admin/categories');
  const click = (name: string) => page.getByRole('button', { name, exact: true }).click();
  await expect(page.getByRole('combobox', { name: '나루닥스' })).toBeVisible();
  await shot(page, 'categories');
  await click('문서 카테고리 삭제');
  await expect(page.getByRole('dialog')).toContainText('다른 카테고리');
  await page.keyboard.press('Escape');
  expect(writes).toHaveLength(0);
  await click('카테고리 추가');
  const input = page.getByRole('textbox');
  await input.fill('문서');
  await click('저장');
  await expect(page.getByRole('alert')).toContainText('이미 사용');
  await input.fill('팀');
  await click('저장');
  await click('팀 이름 변경');
  await input.fill('공통');
  await click('저장');
  await click('공통 카테고리 삭제');
  await click('카테고리 삭제');
  await expect(page.getByRole('dialog')).toHaveCount(0);
  const select = page.getByRole('combobox', { name: '나루닥스' });
  await select.selectOption('c');
  await expect(select).toHaveValue('c');
  expect(writes.at(-1)).toBe('PUT services/2/category');
});
