import { expect } from '@playwright/test';

const rows = (page) => page.locator('.doc-body .ProseMirror');
const saved = (page) => expect(page.locator('output')).toHaveText('저장됨', { timeout: 10000 });

// 응답을 꾸미지 않고 실제 편집기가 만든 요청 한 건의 전달 시점만 제어한다.
async function delay(page, endpoint, edit) {
  let held;
  await page.route(
    '**/' + endpoint,
    (route) => {
      held = route;
    },
    { times: 1 },
  );
  await edit();
  await expect.poll(() => Boolean(held)).toBe(true);
  return held;
}

async function deliver(route, status) {
  const response = await route.fetch();
  expect(response.status()).toBe(status);
  const body = await response.json();
  if (status === 409) expect(body.code).toBe('DOC_RESYNC_REQUIRED');
  await route.fulfill({ response });
  return body;
}

async function remove(page, index) {
  await page.locator('.block-handle').nth(index).click();
  await page.getByRole('menuitem', { name: '삭제', exact: true }).click();
}

export async function concurrency(owner, guest, { doc, file, member }, step) {
  const api = new URL('/api/v1/', owner.url()).href;
  const path = api + 'docs/documents/' + doc;
  const snapshot = async (url = path) => {
    const response = await owner.request.get(url);
    expect(response.status()).toBe(200);
    return response.json();
  };
  const replay = async (page, endpoint, data) => {
    const session = await page.request.get(api + 'auth/session');
    return page.request.post(path + '/' + endpoint, {
      headers: { 'x-csrf-token': session.headers()['x-csrf-token'] },
      data,
    });
  };
  const pair = [owner, guest];
  const check = async (expected) => {
    for (const page of pair) {
      await saved(page);
      await expect(rows(page)).toHaveText(expected, { timeout: 10000 });
    }
  };
  step('하위 페이지에 두 문단 준비');
  const root = await snapshot();
  await owner.getByRole('button', { name: '하위 페이지 만들기' }).click();
  const dialog = owner.getByRole('dialog');
  await dialog.getByLabel('페이지 제목').fill('공동 회의록');
  await dialog.getByRole('button', { name: '하위 페이지 만들기' }).click();
  await saved(owner);
  await owner.locator('.doc-tree').getByRole('link', { name: '공동 회의록' }).click();
  await expect(owner.locator('.doc-page-title')).toHaveText('공동 회의록');
  const child = owner.url();
  const pageId = child.split('/').at(-1);
  const current = () => snapshot(path + '?pageId=' + pageId);
  await rows(owner).first().fill('안건');
  await saved(owner);
  await owner.keyboard.press('End');
  await owner.keyboard.press('Enter');
  await saved(owner);
  await rows(owner).nth(1).fill('결론');
  await saved(owner);
  await guest.goto(child);
  await check(['안건', '결론']);

  let approvedMove;
  for (const moveFirst of [true, false]) {
    step(moveFirst ? '이동 승인 후 오래된 삭제 거절' : '삭제 승인 후 오래된 이동 거절');
    const before = await current();
    const index = moveFirst ? 0 : 1;
    const move = () =>
      rows(owner)
        .nth(index)
        .press(moveFirst ? 'Alt+ArrowDown' : 'Alt+ArrowUp');
    const moving = await delay(owner, 'blocks', move);
    const deleting = await delay(guest, 'blocks', () => remove(guest, index));
    for (const request of [moving, deleting]) {
      expect(request.request().postDataJSON()).toMatchObject({
        pageId,
        baseSeq: before.headSeq,
        blockId: before.blocks[index].blockId,
      });
    }
    const [first, late] = moveFirst ? [moving, deleting] : [deleting, moving];
    expect((await deliver(first, 200)).seq).toBe(before.headSeq + 1);
    await deliver(late, 409);
    const loser = moveFirst ? guest : owner;
    await expect(loser.locator('.history-notice')).toContainText('블록');
    await check(moveFirst ? ['결론', '안건'] : ['결론']);
    const after = await current();
    expect(after.headSeq).toBe(before.headSeq + 1);
    expect(after.blocks.map((b) => b.blockId)).toEqual(
      moveFirst ? [before.blocks[1].blockId, before.blocks[0].blockId] : [before.blocks[0].blockId],
    );
    await expect(rows(loser).last()).toBeEditable();
    if (moveFirst) {
      approvedMove = moving.request().postDataJSON();
    } else {
      // 삭제된 블록에 과거 승인된 이동과 거절된 이동을 모두 다시 보내도 되살아나지 않는다.
      const duplicate = await replay(owner, 'blocks', approvedMove);
      expect(duplicate.status()).toBe(200);
      expect((await duplicate.json()).seq).toBe(approvedMove.baseSeq + 1);
      const stale = await replay(owner, 'blocks', moving.request().postDataJSON());
      expect(stale.status()).toBe(409);
      expect(await current()).toEqual(after);
    }
  }

  step('먼저 입력한 요청을 나중에 전달하고 승인 응답이 유실된 요청을 다시 전송');
  const base = await current();
  const early = await delay(guest, 'changes', () => rows(guest).first().fill('회의 결론'));
  const late = await delay(owner, 'changes', () => rows(owner).first().fill('결론 확정'));
  const original = late.request().postDataJSON();
  expect(original).toMatchObject({ pageId, baseSeq: base.headSeq, range: { start: 2, end: 2 } });
  expect(early.request().postDataJSON()).toMatchObject({
    pageId,
    baseSeq: base.headSeq,
    range: { start: 0, end: 0 },
  });
  const approved = await late.fetch();
  expect((await approved.json()).seq).toBe(base.headSeq + 1);
  const retry = await delay(owner, 'changes', () => late.abort('failed'));
  expect(retry.request().postDataJSON()).toEqual(original);
  expect((await deliver(early, 200)).seq).toBe(base.headSeq + 2);
  expect((await deliver(retry, 200)).seq).toBe(base.headSeq + 1);
  await check(['회의 결론 확정']);
  for (const page of pair) await page.reload();
  await check(['회의 결론 확정']);
  const reopened = await current();
  expect(reopened.headSeq).toBe(base.headSeq + 2);
  expect(reopened.blocks).toMatchObject([
    { blockId: base.blocks[0].blockId, text: '회의 결론 확정' },
  ]);
  expect((await snapshot()).blocks).toEqual(root.blocks);

  step('본문 승인 대기 중 다른 사용자가 이동하면 대기하던 삭제를 취소');
  await rows(owner).first().click();
  await owner.keyboard.press('End');
  await owner.keyboard.press('Enter');
  await saved(owner);
  await rows(owner).last().fill('다음 일정');
  await check(['회의 결론 확정', '다음 일정']);
  const before = await current();
  const waiting = await delay(guest, 'changes', () => rows(guest).first().fill('메모'));
  await remove(guest, 1);
  await rows(owner).last().press('Alt+ArrowUp');
  await saved(owner);
  await deliver(waiting, 200);
  await check(['다음 일정', '메모']);
  expect((await current()).headSeq).toBe(before.headSeq + 2);

  step('원격에서 삭제한 블록의 미승인 원문 보존');
  const orphan = await delay(guest, 'changes', () => rows(guest).first().fill('삭제 전 초안'));
  await remove(owner, 0);
  await saved(owner);
  const refresh = guest.waitForResponse((response) => {
    const url = new URL(response.url());
    return (
      url.searchParams.get('pageId') === pageId &&
      url.searchParams.get('afterSeq') === String(before.headSeq + 2)
    );
  });
  await deliver(orphan, 409);
  expect((await (await refresh).json()).fullSnapshot).toBe(true);
  await expect(guest.locator('output')).toHaveText('저장 보류');
  await expect(rows(guest).first()).toHaveText('삭제 전 초안');
  await expect(rows(guest).first()).toHaveAttribute('contenteditable', 'false');
  expect((await current()).blocks.map((b) => b.text)).toEqual(['메모']);

  step('두 블록 삭제가 이동과 겹치면 전체를 거절하고 편집 잠금을 해제');
  await guest.reload();
  await saved(guest);
  await rows(owner).first().click();
  await owner.keyboard.press('End');
  await owner.keyboard.press('Enter');
  await check(['메모', '']);
  await rows(owner).last().press('Enter');
  await saved(owner);
  await rows(owner).last().fill('추가 안건');
  await check(['메모', '', '추가 안건']);
  const batchBase = await current();
  const batch = await delay(guest, 'blocks', async () => {
    await guest
      .locator('.block-handle')
      .nth(1)
      .click({ modifiers: ['Shift'] });
    await guest
      .locator('.block-handle')
      .nth(2)
      .click({ modifiers: ['Shift'] });
    await guest.getByRole('button', { name: '선택 블록 삭제' }).click();
    await guest.getByRole('button', { name: '삭제 확인' }).click();
  });
  await rows(owner).last().press('Alt+ArrowUp');
  await saved(owner);
  await deliver(batch, 409);
  await check(['메모', '추가 안건', '']);
  expect((await current()).headSeq).toBe(batchBase.headSeq + 1);
  await expect(rows(guest).nth(1)).toBeEditable();
  await expect(rows(guest).nth(2)).toBeEditable();

  step('겹친 본문 수정은 보류하고 충돌하지 않은 원격 문단은 갱신');
  const edits = [];
  guest.on('request', (request) => {
    if (request.url() === path + '/changes') edits.push(request.postDataJSON());
  });
  const overlap = await delay(guest, 'changes', () => rows(guest).first().fill('보류한 원문'));
  await rows(owner).first().fill('승인된 본문');
  await saved(owner);
  await rows(owner).last().fill('다른 문단의 변경');
  await saved(owner);
  const final = await current();
  await deliver(overlap, 409);
  await expect(guest.locator('output')).toHaveText('저장 보류');
  await expect(rows(guest)).toHaveText(['보류한 원문', '추가 안건', '다른 문단의 변경']);
  await expect(guest.getByRole('alert')).toContainText('복사');
  await expect(rows(guest).first()).toHaveAttribute('contenteditable', 'false');

  step('공유 회수 후 보류 원문 제거와 기존 승인 요청 재전송 거절');
  const session = await owner.request.get(api + 'auth/session');
  const revoke = await owner.request.delete(api + 'drive/files/' + file + '/shares/' + member, {
    headers: { 'x-csrf-token': session.headers()['x-csrf-token'] },
  });
  expect(revoke.status()).toBe(204);
  await expect(guest.locator('output')).toHaveText('연결 종료', { timeout: 10000 });
  await expect(guest.locator('.doc-tree,.doc-page-title,.doc-path,.ProseMirror')).toHaveCount(0);
  await expect(guest.locator('body')).not.toContainText('보류한 원문');
  expect(edits).toEqual([overlap.request().postDataJSON()]);
  const blocked = await replay(guest, 'changes', early.request().postDataJSON());
  expect(blocked.status()).toBe(404);
  expect(await current()).toEqual(final);
  expect((await snapshot()).blocks).toEqual(root.blocks);
}
