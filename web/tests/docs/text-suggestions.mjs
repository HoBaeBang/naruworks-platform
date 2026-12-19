import { expect } from '@playwright/test';
import { viewControls } from './database-views.mjs';

export async function textSuggestions(owner, guest, address, step) {
  const { dialog, saved, shot } = viewControls(owner);
  const button = (page, name) => page.getByRole('button', { name, exact: true });
  const click = async (page, name) => button(page, name).click();
  const line = (page) => page.locator('.ProseMirror').first();
  const choose = async (page, start, end) => {
    await line(page).evaluate(
      (root, [a, b]) => {
        const text = root.querySelector('p').firstChild;
        window.getSelection().setBaseAndExtent(text, a, text, b);
      },
      [start, end],
    );
  };
  const phrase = '겨울 ❄️🎨';
  const text = '첫 전시 ' + phrase + ' · 두 번째 전시 ' + phrase;
  const first = text.indexOf(phrase);
  const last = text.lastIndexOf(phrase);
  await owner.setViewportSize({ width: 1360, height: 960 });
  await guest.setViewportSize({ width: 390, height: 844 });
  await Promise.all([owner.goto(address), guest.goto(address)]);
  await saved();
  await expect(guest.locator('output')).toHaveText('보기 전용');
  step('빈 문단에서도 보기 회원이 커서 삽입 제안 창을 열 수 있음');
  await click(guest, '문서 도구 더보기');
  await line(guest).click();
  await click(guest, '본문 수정 제안');
  await expect(dialog(guest).getByText('커서에 삽입')).toBeVisible();
  await guest.keyboard.press('Escape');
  await line(owner).click();
  await owner.keyboard.insertText(text);
  await expect(line(guest)).toHaveText(text);
  const panel = dialog(guest);
  const review = dialog(owner);
  const publishedVersions = async () => {
    await saved();
    await click(owner, '버전 기록');
    await expect(review.locator('.version-head')).toContainText('발행 완료', { timeout: 12000 });
    return review.locator('ol button');
  };
  step('전체 복원 전 첫 문단이 저장된 발행본 확인');
  const prior = await (await publishedVersions()).first().locator('b').innerText();
  await owner.keyboard.press('Escape');
  const openReview = async () => owner.getByRole('button', { name: /^(본문 수정 )?제안$/ }).click();
  step('제안 전용 회원이 두 번째 문구 뒤에 삽입하고 다른 기기의 편집자가 수락');
  await expect(guest.locator('[contenteditable=true]')).toHaveCount(0);
  await choose(guest, last, text.length);
  await expect(button(guest, '본문 수정 제안')).toBeVisible();
  await guest.keyboard.press('Control+Alt+j');
  await expect(button(panel, '뒤에 삽입')).toHaveAttribute('aria-pressed', 'true');
  const inserted = ' · 입장 무료';
  await panel.getByLabel('삽입할 내용').fill('   ');
  await expect(button(panel, '제안 등록')).toBeDisabled();
  await panel.getByLabel('삽입할 내용').fill(inserted);
  step('다른 문단을 편집해도 삽입 위치와 제안 초안 유지');
  const elsewhere = (page) => page.locator('.ProseMirror').nth(1);
  const editElsewhere = async (text) => {
    await elsewhere(owner).click();
    await owner.keyboard.press('End');
    await owner.keyboard.insertText(text);
    await expect(elsewhere(guest)).toContainText(text);
    await saved();
    await expect(panel.getByLabel('삽입할 내용')).toHaveValue(inserted);
    await expect(panel.locator('form ins')).toHaveText(inserted);
  };
  await editElsewhere('다른 문단');
  await shot(guest, 'draft');
  step('전체 복원 직후 변경된 문단의 초안만 차단하고 동일한 문단의 입력 유지');
  const second = await guest.context().newPage();
  await second.goto(address);
  await expect(elsewhere(second)).toHaveText('다른 문단');
  // 본문이 먼저 표시되므로 제안 권한을 다시 확인한 뒤 선택 이벤트를 보낸다.
  await expect(second.locator('output')).toHaveText('보기 전용');
  await expect(second.locator('.doc-review strong')).toHaveText('제안 허용');
  await elsewhere(second).evaluate((root) => {
    const node = root.querySelector('p').firstChild;
    window.getSelection().setBaseAndExtent(node, 0, node, node.length);
  });
  await click(second, '본문 수정 제안');
  await dialog(second).getByLabel('삽입할 내용').fill('복원 전 초안');
  const versions = await publishedVersions();
  await versions.getByText(prior, { exact: true }).click();
  await click(review, '문서 전체 복원 검토');
  await click(review, '이 버전으로 문서 전체 복원');
  await expect(review.getByRole('status')).toContainText('승인 #');
  for (const tab of [guest, second]) {
    await expect(elsewhere(tab)).toHaveText('');
    await expect(line(tab)).toHaveText(text);
  }
  await expect(dialog(second)).toContainText('본문이 바뀌었습니다. 닫고 다시 선택하세요.');
  await expect(button(dialog(second), '제안 등록')).toHaveCount(0);
  await expect(panel.getByLabel('삽입할 내용')).toHaveValue(inserted);
  await expect(button(panel, '제안 등록')).toBeEnabled();
  await expect(panel.locator('article')).toHaveCount(0);
  await shot(guest, 'restore-kept');
  await shot(second, 'restore-blocked');
  await second.close();
  await owner.keyboard.press('Escape');
  step('승인된 등록 응답을 두 번 잃고 본문 순번이 달라진 뒤 다시 보내도 한 건');
  const attempts = [];
  await guest.route('**/suggestions', async (route) => {
    if (route.request().method() !== 'POST') return route.continue();
    attempts.push(route.request().postDataJSON());
    if (attempts.length > 2) return route.continue();
    expect((await route.fetch()).ok()).toBe(true);
    return route.abort();
  });
  await button(panel, '제안 등록').press('Enter');
  await expect(panel.getByRole('alert')).toContainText('저장 결과를 확인하지 못했습니다.');
  await expect(panel.locator('article ins')).toHaveText(inserted);
  await editElsewhere(' 변경');
  await button(panel, '제안 등록').press('Enter');
  await expect(panel.getByText('제안을 등록했습니다.')).toBeVisible();
  await guest.unroute('**/suggestions');
  expect(attempts).toHaveLength(3);
  expect(attempts[1]).toEqual(attempts[0]);
  expect(attempts[2]).toEqual(attempts[0]);
  await expect(panel.locator('article')).toHaveCount(1);
  await expect(panel.locator('article ins')).toHaveText(inserted);
  await expect(panel.getByRole('button', { name: /수락|거절/ })).toHaveCount(0);
  await expect(line(owner)).toHaveText(text);
  await openReview();
  await expect(review.locator('article ins')).toHaveText(inserted);
  await shot(owner, 'desktop');
  await button(review, '수락').press('Enter');
  const edited = text + inserted;
  await expect(line(guest)).toHaveText(edited);
  await expect(line(owner)).toHaveText(edited);
  await click(panel, '기록 · 1');
  await expect(panel.getByText('수락됨', { exact: true })).toBeVisible();
  await guest.keyboard.press('Escape');
  step('영문 모바일 다크 모드에서 삭제를 제안하고 원문으로 이동');
  await click(guest, '회원 메뉴');
  for (const name of ['어둡게', 'EN']) {
    const response = guest.waitForResponse('**/api/v1/account/profile');
    await click(guest, name);
    expect((await response).ok()).toBe(true);
  }
  await guest.keyboard.press('Escape');
  await expect(guest.locator('html')).toHaveAttribute('data-theme', 'dark');
  await expect(guest.locator('output')).toHaveText('Read only');
  await choose(guest, last, text.length);
  await click(guest, 'Suggest an edit');
  await click(panel, 'Delete selection');
  await expect(panel.locator('del')).toHaveText(phrase);
  expect(await panel.evaluate((el) => el.scrollWidth <= el.clientWidth)).toBe(true);
  await shot(guest, 'mobile');
  await click(panel, 'Submit suggestion');
  await expect(panel.locator('article del')).toHaveText(phrase);
  await click(panel, 'Go to text');
  await expect
    .poll(() =>
      guest.evaluate(() => {
        const range = CSS.highlights.get('docs-thread')?.values().next().value;
        return range && [range.startOffset, range.endOffset, range.toString()];
      }),
    )
    .toEqual([last, text.length, phrase]);
  await expect(review.locator('article del')).toHaveText(phrase);
  await click(review, '거절');
  await expect(button(review, '기록 · 2')).toBeVisible();
  await click(guest, 'Suggestions');
  await click(panel, 'History · 2');
  await expect(panel.getByText('Rejected', { exact: true })).toBeVisible();
  await expect(line(guest)).toHaveText(edited);
  await guest.keyboard.press('Escape');
  step('다른 기기에서 수정된 본문에 오래된 초안을 적용하지 않음');
  await choose(guest, first, first + phrase.length);
  await click(guest, 'Suggest an edit');
  await click(panel, 'Insert before');
  await panel.getByLabel('Text to insert').fill('보류');
  await owner.keyboard.press('Escape');
  await line(owner).click();
  await owner.keyboard.press('Home');
  await owner.keyboard.insertText('안내 · ');
  await expect(line(guest)).toHaveText('안내 · ' + edited);
  await expect(panel.getByText('Text changed. Close and select again.')).toBeVisible();
  await expect(button(panel, 'Submit suggestion')).toHaveCount(0);
  await guest.keyboard.press('Escape');
  step('커서 삽입과 HTML 문자열을 일반 글로 제안');
  await choose(guest, 2, 2);
  await click(guest, 'Suggest an edit');
  const literal = '<b>안내</b>';
  await panel.getByLabel('Text to insert').fill(literal);
  await click(panel, 'Submit suggestion');
  await expect(panel.locator('article ins')).toHaveText(literal);
  await expect(panel.locator('article ins b')).toHaveCount(0);
  await openReview();
  await expect(review.locator('article ins')).toHaveText(literal);
  await click(review, '거절');
  await expect(button(panel, 'History · 3')).toBeVisible();
  step('다른 기기의 제안 허용 회수 후 오래된 조회 응답과 초안 폐기');
  await owner.keyboard.press('Escape');
  await guest.keyboard.press('Escape');
  await choose(guest, 0, 2);
  await click(guest, 'Suggest an edit');
  await panel.getByLabel('Text to insert').fill('회수 전 초안');
  let release;
  await guest.route('**/suggestions?includeFormatting=true', async (route) => {
    const response = await route.fetch();
    const result = await response.json();
    if (result.canPropose && !release) {
      release = () => route.fulfill({ response });
    } else await route.fulfill({ response });
  });
  await expect.poll(() => Boolean(release)).toBe(true);
  await click(owner, '회원 공유');
  await click(review, '변경');
  await review.getByRole('checkbox', { name: '제안 허용' }).uncheck();
  await click(review, '저장');
  await expect(panel.getByText('Read only', { exact: true })).toBeVisible();
  await expect(panel.locator('textarea')).toHaveCount(0);
  await release();
  await guest.unroute('**/suggestions?includeFormatting=true');
  await expect(panel.getByText('Read only', { exact: true })).toBeVisible();
  await click(review, '변경');
  await review.getByRole('checkbox', { name: '제안 허용' }).check();
  await click(review, '저장');
  await expect(panel.getByLabel('Text to insert')).toHaveValue('');
  await guest.keyboard.press('Escape');
  await expect(panel).toHaveCount(0);
}
