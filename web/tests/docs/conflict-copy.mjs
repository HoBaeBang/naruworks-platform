import { expect } from '@playwright/test';
import { viewControls } from './database-views.mjs';

const rows = (page) => page.locator('.doc-body .ProseMirror');
const line = (page) => rows(page).first();

export async function conflictCopy(owner, guest, address, step) {
  const { shot } = viewControls(owner);
  const saved = (page) => expect(page.locator('output')).toHaveText(page === owner ? 'Saved' : '저장됨');
  await guest.setViewportSize({ width: 1360, height: 920 });
  await owner.setViewportSize({ width: 390, height: 844 });
  await Promise.all([owner,guest].map((page) => page.goto(address)));
  await saved(owner);
  await saved(guest);
  await line(guest).fill('개막일은 금요일입니다.');
  await saved(guest);
  await rows(guest).last().fill('복사하지 않을 다른 문단');
  await saved(guest);
  await expect(rows(owner)).toHaveText(['개막일은 금요일입니다.', '복사하지 않을 다른 문단']);

  async function conflict(editor, other, draft, accepted, name) {
    step('편집 중 상대가 같은 글자를 먼저 바꾸고 승인 전 입력을 추가');
    let held;
    await editor.route('**/changes', (route) => { held = route; }, { times: 1 });
    await line(editor).fill(draft);
    await expect.poll(() => Boolean(held)).toBe(true);
    await line(other).fill(accepted);
    await saved(other);
    await line(editor).fill(draft + ' 🎨');
    const denied = await held.fetch();
    expect(denied.status()).toBe(409);
    expect((await denied.json()).code).toBe('DOC_RESYNC_REQUIRED');

    step('사본 응답 유실 후 같은 변경을 보내고 보류 원문과 사본 위치 확인');
    let original, receipt, requests = 0;
    await editor.route('**/conflict-copies', async (route) => {
      requests++;
      const response = await route.fetch();
      if (requests === 1) {
        original = route.request().postData();
        expect(JSON.parse(original).change).toEqual(held.request().postDataJSON());
        expect(JSON.parse(original).draft).toBe(draft + ' 🎨');
        receipt = await response.json();
        return route.abort('failed');
      }
      expect(route.request().postData() === original).toBe(true);
      expect(await response.json()).toEqual(receipt);
      return route.fulfill({ response });
    });
    await held.fulfill({ response: denied });
    const alert = editor.locator('.doc-conflict');
    const mobile = editor === owner;
    await expect(alert).toContainText(mobile ? 'original folder' : '원본 폴더');
    await expect(alert).toContainText(mobile ? 'conflicting paragraph' : '충돌한 문단');
    const link = alert.getByRole('link', { name: mobile ? /Open copy/ : /사본 열기/ });
    await expect(link).toContainText(name);
    expect(requests).toBe(2);
    await expect(line(editor)).toHaveText(draft + ' 🎨');
    await expect(line(editor)).toHaveAttribute('contenteditable','false');
    await expect(line(other)).toHaveText(accepted);
    if (mobile) await expect(editor.locator('html')).toHaveAttribute('data-theme','dark');
    await link.focus();
    await expect(link).toBeFocused();
    expect(await editor.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    await shot(editor, mobile ? 'conflict-mobile' : 'conflict-desktop');

    step('키보드로 사본을 새 탭에서 열고 사본 한 문단과 원본 두 문단을 대조');
    const opened = editor.context().waitForEvent('page');
    await link.press('Enter');
    const copy = await opened;
    await expect(copy).toHaveURL(address.replace(/[^/]+$/,receipt.documentId));
    await expect(rows(copy)).toHaveText([draft + ' 🎨']);
    await expect(line(copy)).toBeEditable();
    await copy.close();
    editor.once('dialog', (dialog) => dialog.accept());
    await editor.reload();
    await saved(editor);
    await expect(rows(editor)).toHaveText([accepted, '복사하지 않을 다른 문단']);
  }
  await conflict(guest,owner,'개막일은 토요일입니다.','개막일은 화요일입니다.','문서 (충돌 사본)');
  await conflict(owner,guest,'개막일은 일요일입니다.','개막일은 목요일입니다.','문서 (충돌 사본 2)');
}
