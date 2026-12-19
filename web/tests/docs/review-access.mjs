import { expect } from '@playwright/test';

export async function reviewAccess(owner, first, second, address, recipient, step) {
  const dialog = owner.getByRole('dialog');
  const button = (scope, name) => scope.getByRole('button', { name, exact: true });
  const checkbox = name => dialog.getByRole('checkbox', { name, exact: true });
  const press = async name => button(dialog, name).press('Enter');
  const edit = async () => {
    await press('변경');
    await expect(checkbox('다운로드 허용')).toBeChecked();
  };
  const save = async () => {
    await press('저장');
    await expect(dialog.getByRole('combobox')).toHaveCount(0);
  };
  const capture = async (page, name) => {
    if (process.env.DOCS_PAGE_SHOTS) await page.screenshot({
      path: process.env.DOCS_PAGE_SHOTS + '/' + name + '.png',
      style: '.grant-person small { display: none !important; }',
    });
  };
  const viewers = [first, second];
  const check = async text => {
    for (const tab of viewers) {
      await expect(tab.locator('output')).toHaveText('보기 전용');
      await expect(button(tab, '회원 공유')).toHaveCount(0);
      await expect(button(tab, '댓글')).toBeVisible();
      await expect(button(tab, '제안')).toBeVisible();
      await expect(tab.locator('.doc-paper')).not.toContainText('제안 작성은 아직 지원하지 않습니다.');
      if (text) await expect(tab.locator('.doc-review strong')).toHaveText(text);
      else await expect(tab.locator('.doc-review')).toHaveCount(0);
      await expect(tab.locator('[contenteditable=true]')).toHaveCount(0);
    }
  };
  await owner.setViewportSize({ width: 1360, height: 980 });
  await second.setViewportSize({ width: 390, height: 844 });
  step('문서에서 소유자가 회원 공유를 열고 다운로드와 추가 권한을 각각 선택');
  await owner.goto(address);
  await expect(owner.locator('output')).toHaveText('저장됨');
  await button(owner, '회원 공유').press('Enter');
  await dialog.getByLabel('전체 이메일 주소 입력').fill(recipient);
  await press('검색');
  const role = dialog.getByRole('combobox', { name: '권한' });
  await expect(role).toHaveValue('view');
  await expect(checkbox('다운로드 허용')).not.toBeChecked();
  for (const key of ['댓글 허용', '제안 허용']) await expect(checkbox(key)).toBeDisabled();
  await checkbox('다운로드 허용').press('Space');
  await checkbox('댓글 허용').press('Space');
  await checkbox('다운로드 허용').press('Space');
  await expect(checkbox('댓글 허용')).not.toBeChecked();
  await checkbox('다운로드 허용').press('Space');
  await checkbox('제안 허용').press('Space');
  await role.selectOption('edit');
  await expect(checkbox('제안 허용')).toHaveCount(0);
  await role.selectOption('view');
  await expect(checkbox('제안 허용')).not.toBeChecked();
  await expect(checkbox('다운로드 허용')).not.toBeChecked();
  await checkbox('다운로드 허용').press('Space');
  await checkbox('댓글 허용').press('Space');
  await expect(dialog.locator('.grant-review small')).toHaveText(
    '댓글·제안 작성을 따로 허용할 수 있습니다. 본문 수정과 제안 수락·거절에는 편집 권한이 필요합니다.',
  );
  await capture(owner, 'desktop');
  await press('공유하기');
  await expect(dialog.locator('.grant-row')).toContainText('댓글 허용');
  let firstChangeSignals = 0;
  second.on('websocket', socket => {
    if (socket.url().endsWith('/live')) socket.on('framereceived', ({ payload }) => {
      if (JSON.parse(payload).headSeq === 1) firstChangeSignals++;
    });
  });
  await Promise.all(viewers.map(tab => tab.goto(address)));
  await button(second, '문서 도구 더보기').press('Enter');
  await check('댓글 허용');
  step('본문 편집 없이 두 보기 기기의 댓글과 제안 권한 변경·회수');
  await edit();
  await checkbox('댓글 허용').press('Space');
  await checkbox('제안 허용').press('Space');
  await save();
  await check('제안 허용');
  await edit();
  await checkbox('댓글 허용').press('Space');
  await save();
  await check('댓글 허용 · 제안 허용');
  await expect(second.locator('.doc-review')).toContainText('본문을 선택한 뒤 제안을 열어 보세요.');
  await capture(second, 'viewer');
  step('본문 변경 조회 중 같은 순번으로 두 권한을 회수하고 늦은 응답 폐기');
  const changes = url => url.searchParams.has('afterSeq') && url.pathname.includes('/docs/documents/');
  let held;
  let refreshed = false;
  await second.route(changes, async route => {
    const response = await route.fetch();
    const snapshot = await response.json();
    if (snapshot.headSeq === 1 && snapshot.canComment && snapshot.canSuggest && !held) {
      held = () => route.fulfill({ response });
      return;
    }
    if (snapshot.headSeq === 1 && !snapshot.canComment && !snapshot.canSuggest) refreshed = true;
    await route.fulfill({ response });
  });
  try {
    await owner.keyboard.press('Escape');
    await owner.locator('[contenteditable=true]').first().fill('공유한 문서의 첫 변경');
    await expect.poll(() => Boolean(held)).toBe(true);
    await button(owner, '회원 공유').press('Enter');
    await edit();
    await checkbox('댓글 허용').press('Space');
    await checkbox('제안 허용').press('Space');
    await save();
    await expect.poll(() => firstChangeSignals).toBeGreaterThanOrEqual(2);
    await expect(first.locator('.doc-review')).toHaveCount(0);
    await expect(second.locator('.doc-review')).toHaveCount(0);
    await held();
    await expect.poll(() => refreshed).toBe(true);
    await expect(second.getByText('공유한 문서의 첫 변경')).toBeVisible();
    await check('');
  } finally {
    await second.unroute(changes);
  }
  await owner.keyboard.press('Escape');
  await expect(button(owner, '회원 공유')).toBeFocused();
  step('영문 모바일 다크 모드에서 추가 권한 설정과 공유 취소');
  await owner.setViewportSize({ width: 390, height: 844 });
  await button(owner, '회원 메뉴').click();
  for (const name of ['어둡게', 'EN']) {
    const saved = owner.waitForResponse('**/api/v1/account/profile');
    await button(owner, name).click();
    expect((await saved).ok()).toBe(true);
  }
  await expect(owner.locator('html')).toHaveAttribute('data-theme', 'dark');
  await expect(owner.locator('output')).toHaveText('Saved');
  await owner.keyboard.press('Escape');
  await button(owner, 'Share file').click();
  await press('Change');
  await checkbox('Allow suggestions').check();
  await expect(checkbox('Allow comments')).not.toBeChecked();
  expect(await dialog.evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true);
  await expect(dialog.locator('.grant-review small')).toHaveText(
    'Viewers can write comments or suggest edits when allowed. Editing text and accepting or rejecting suggestions require edit access.',
  );
  await capture(owner, 'mobile');
  await press('Save');
  await check('제안 허용');
  await press('Change');
  await press('Remove access');
  await press('Remove access');
  await expect(dialog).toContainText('No members have access yet.');
  for (const tab of viewers) {
    await expect(tab.locator('output')).toHaveText('연결 종료', { timeout: 10000 });
    await expect(tab.locator('.doc-review')).toHaveCount(0);
  }
}
