import { expect } from '@playwright/test';

export async function markdown(page, url, step) {
  const saved = () => expect(page.locator('output')).toHaveText('저장됨', { timeout: 10000 });
  const rows = page.locator('.doc-block');
  const text = (i) => rows.nth(i).locator('.ProseMirror');
  const button = (name) => page.getByRole('button', { name, exact: true });
  const type = async (value) => page.keyboard.type(value);
  const insert = async (value) => page.keyboard.insertText(value);
  const shot = async (name) => {
    if (process.env.MARKDOWN_SHOTS)
      await page.screenshot({
        path: process.env.MARKDOWN_SHOTS + '/' + name + '.png',
        fullPage: true,
      });
  };
  async function add() {
    const count = await rows.count();
    await rows.last().locator('.block-handle').click();
    await page.getByRole('menuitem', { name: '아래에 추가', exact: true }).click();
    await expect(rows).toHaveCount(count + 1);
    await saved();
    await text(count).focus();
  }
  step('자동 변환 문서 만들기');
  await page.goto(url + '/docs');
  await page.getByRole('textbox', { name: '문서 제목' }).fill('나루닥스 출시 준비');
  await button('문서 만들기').click();
  await saved();
  await page.setViewportSize({ width: 1280, height: 880 });
  const other = await page.context().newPage();
  await other.goto(page.url());
  await expect(other.locator('output')).toHaveText('저장됨');
  step('접두사 변환 직후 연속 한글 입력과 실행 취소');
  await text(0).focus();
  await type('## ');
  await saved();
  await expect(rows.first()).toHaveAttribute('data-kind', 'heading2');
  await button('실행 취소').click();
  await expect(rows.first()).toHaveAttribute('data-kind', 'paragraph');
  await expect(text(0)).toHaveText('## ');
  await saved();
  await button('다시 실행').click();
  await expect(rows.first()).toHaveAttribute('data-kind', 'heading2');
  await saved();
  await insert('이번 주 작업');
  await saved();
  await expect(other.locator('.doc-block').first()).toHaveAttribute('data-kind', 'heading2');
  step('기호 저장이 늦어지는 동안 입력과 Enter 보존');
  await add();
  let release;
  const gate = new Promise((r) => (release = r));
  await page.route('**/blocks', async (route) => {
    if (route.request().postDataJSON().operation.action === 'markdown') await gate;
    await route.continue();
  });
  await type('- ');
  await insert('편집기 사용 안내 작성');
  await page.keyboard.press('Enter');
  await insert('모바일 화면 최종 점검');
  release();
  await saved();
  await page.unroute('**/blocks');
  for (const i of [1, 2]) await expect(rows.nth(i)).toHaveAttribute('data-kind', 'bullet');
  await expect(text(1)).toHaveText('편집기 사용 안내 작성');
  await expect(text(2)).toHaveText('모바일 화면 최종 점검');
  step('체크 항목과 인용문 변환');
  await add();
  await type('[x] ');
  await insert('화면 설계 검토');
  await saved();
  await expect(rows.last().getByRole('checkbox')).toHaveAttribute('aria-checked', 'true');
  await add();
  await type('- [ ] ');
  await insert('팀 피드백 반영');
  await saved();
  await expect(rows.last().getByRole('checkbox')).toHaveAttribute('aria-checked', 'false');
  await add();
  await type('> ');
  await insert('공개 전에는 모든 링크를 한 번 더 확인합니다.');
  await saved();
  await expect(rows.last()).toHaveAttribute('data-kind', 'quote');
  step('한글·이모지 인라인 서식과 실행 취소');
  await add();
  await insert('🚤 ');
  await type('**');
  await insert('공개 일정');
  await type('**');
  await saved();
  await expect(text(6).locator('strong')).toHaveText('공개 일정');
  await button('실행 취소').click();
  await expect(text(6)).toHaveText('🚤 **공개 일정**');
  await saved();
  await button('다시 실행').click();
  await expect(text(6).locator('strong')).toHaveText('공개 일정');
  await saved();
  await type(' ~~');
  await insert('목요일');
  await type('~~ ');
  await type('*');
  await insert('금요일');
  await type('* ');
  await type('`v1.0`');
  await saved();
  await expect(text(6).locator('s')).toHaveText('목요일');
  await expect(text(6).locator('em')).toHaveText('금요일');
  await expect(text(6).locator('code')).toHaveText('v1.0');
  await page.reload();
  await saved();
  await expect(text(6).locator('strong')).toHaveText('공개 일정');
  await expect(other.locator('.ProseMirror code')).toHaveText('v1.0', { timeout: 10000 });
  await other.close();
  await shot('desktop');
  await page.setViewportSize({ width: 390, height: 844 });
  await shot('mobile');
  step('일반 입력과 붙여넣기, 조합 중인 공백 보호');
  await add();
  await type('x # ');
  await saved();
  await expect(rows.last()).toHaveAttribute('data-kind', 'paragraph');
  await text(7).fill('#');
  await text(7).press('End');
  const allowed = await text(7).evaluate((el) =>
    el.dispatchEvent(
      new InputEvent('beforeinput', {
        bubbles: true,
        cancelable: true,
        inputType: 'insertText',
        data: ' ',
        isComposing: true,
      }),
    ),
  );
  expect(allowed).toBe(true);
  await text(7).evaluate((el) => {
    const data = new DataTransfer();
    data.setData('text/plain', ' **그대로**');
    el.dispatchEvent(
      new ClipboardEvent('paste', { clipboardData: data, bubbles: true, cancelable: true }),
    );
  });
  await saved();
  await expect(text(7)).toHaveText('# **그대로**');
  await expect(rows.last()).toHaveAttribute('data-kind', 'paragraph');
  await expect(text(7).locator('strong')).toHaveCount(0);
  step('먼저 저장된 번호 기호와 공백 변환 직후 실행 취소');
  await add();
  await type('1.');
  await saved();
  await type(' ');
  await page.keyboard.press('Control+z');
  await saved();
  await expect(text(8)).toHaveText('1. ');
  await expect(rows.last()).toHaveAttribute('data-kind', 'paragraph');
  await button('문서 도구 더보기').click();
  await button('다시 실행').click();
  await saved();
  await expect(rows.last()).toHaveAttribute('data-kind', 'numbered');
  await insert('첫 번째 항목');
  await saved();
  await expect(text(8)).toHaveText('첫 번째 항목');
}
