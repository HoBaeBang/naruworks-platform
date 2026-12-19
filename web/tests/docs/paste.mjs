import { fileImport } from './file-import.mjs';
import { expect } from '@playwright/test';

export async function paste(page, url, step) {
  const saved = () => expect(page.locator('output')).toHaveText('저장됨', { timeout: 10000 });
  const rows = page.locator('.ProseMirror');
  const button = (name) => page.getByRole('button', { name, exact: true });
  const shot = async (name) => {
    if (process.env.PASTE_SHOTS)
      await page.screenshot({
        path: process.env.PASTE_SHOTS + '/' + name + '.png',
        fullPage: true,
      });
  };
  async function add() {
    const n = await rows.count();
    await page.locator('.block-handle').last().click();
    await page.getByRole('menuitem', { name: '아래에 추가', exact: true }).click();
    await expect(rows).toHaveCount(n + 1);
    await saved();
    await rows.last().focus();
  }
  const send = async (html, plain = '', plainOnly = false) => {
    const handled = await rows.last().evaluate(
      (el, { html, plain, plainOnly }) => {
        const data = new DataTransfer();
        if (html) data.setData('text/html', html);
        if (plain) data.setData('text/plain', plain);
        if (plainOnly)
          el.dispatchEvent(
            new KeyboardEvent('keydown', {
              code: 'KeyV',
              ctrlKey: true,
              shiftKey: true,
              bubbles: true,
            }),
          );
        return !el.dispatchEvent(
          new ClipboardEvent('paste', { clipboardData: data, bubbles: true, cancelable: true }),
        );
      },
      { html, plain, plainOnly },
    );
    expect(handled).toBe(true);
  };
  step('외부 서식과 선택 범위 교체');
  await page.setViewportSize({ width: 1280, height: 810 });
  await page.goto(url + '/docs');
  await page.getByRole('textbox', { name: '문서 제목' }).fill('디자인팀 주간 소식');
  await button('문서 만들기').click();
  await saved();
  const first = rows.first();
  await first.fill('이번 주 일정');
  await saved();
  await first.press('End');
  await page.keyboard.down('Shift');
  await page.keyboard.press('ArrowLeft');
  await page.keyboard.press('ArrowLeft');
  await page.keyboard.up('Shift');
  expect(await page.evaluate(() => window.getSelection()?.toString())).toBe('일정');
  await send('<strong>주요 소식</strong> 🌿', '주요 소식 🌿');
  await saved();
  await expect(first).toHaveText('이번 주 주요 소식 🌿');
  await expect(first.locator('strong')).toHaveText('주요 소식');
  await button('실행 취소').click();
  await saved();
  await expect(first).toHaveText('이번 주 일정');
  await button('다시 실행').click();
  await saved();
  await expect(first.locator('strong')).toHaveText('주요 소식');
  step('여러 줄과 중첩 서식, 링크 저장');
  const other = await page.context().newPage();
  await other.goto(page.url());
  await expect(other.locator('output')).toHaveText('저장됨');
  await add();
  const html =
    '<p><b>공개 일정</b>은 <del>목요일</del>에서 <mark><em>금요일 오후 2시</em></mark>로 변경되었습니다.</p>' +
    '<p>작업이 끝나면 <a href="https://example.org/design">디자인 검토 문서</a>에 <u>최종 의견</u>을 남겨 주세요.</p>';
  await send(html);
  await saved();
  const second = rows.nth(1);
  await expect(second.locator('em')).toHaveText('금요일 오후 2시');
  await expect(second.locator('[data-highlight=amber]')).toHaveText('금요일 오후 2시');
  await expect(second.locator('s')).toHaveText('목요일');
  await expect(second.locator('u')).toHaveText('최종 의견');
  expect(await second.textContent()).toContain('변경되었습니다.\n작업');
  await expect(other.locator('.ProseMirror a')).toHaveAttribute(
    'href',
    'https://example.org/design',
  );
  await other.close();
  await add();
  await send(
    '<span style="font-weight:700;color:rgb(0,80,210)">배포 준비</span>　<span style="font-style:italic">최종 시안</span>은 <code>v1.2</code>로 정리했습니다.',
  );
  await saved();
  await page.reload();
  await saved();
  await expect(rows.nth(2).locator('[data-color=blue]')).toHaveText('배포 준비');
  await expect(rows.nth(2).locator('code')).toHaveText('v1.2');
  await expect(rows.nth(2).locator('em')).toHaveText('최종 시안');
  await shot('desktop');
  await page.setViewportSize({ width: 390, height: 844 });
  await shot('mobile');
  step('여러 문단의 서식 복사와 재삽입');
  await page.locator('.block-handle').first().click();
  await page.getByRole('menuitem', { name: '여러 블록 선택' }).click();
  await page.locator('.block-handle').nth(1).click();
  await button('선택 문단 서식').click();
  const copied = await page.locator('.inline-tools').evaluate((el) => {
    const data = new DataTransfer();
    el.dispatchEvent(
      new ClipboardEvent('copy', { clipboardData: data, bubbles: true, cancelable: true }),
    );
    return [data.getData('text/html'), data.getData('text/plain')];
  });
  expect(copied[1]).toContain('소식 🌿\n공개 일정');
  await page.keyboard.press('Escape');
  await add();
  await send(...copied);
  await saved();
  await expect(rows.last().locator('strong')).toHaveCount(2);
  await expect(rows.last().locator('a')).toHaveAttribute('href', 'https://example.org/design');
  step('외부 리소스와 임의 멘션 제외');
  await add();
  let requests = 0;
  await page.route('https://example.invalid/**', (route) => {
    requests++;
    return route.abort();
  });
  await send(
    '<script>금지</script><style>잘못된 스타일</style><span hidden>숨김</span><img src="https://example.invalid/photo" alt="그림"><a href="data:text/plain,test">참조</a><a href="https://example.org/" data-page="가짜">문서</a><time data-date="2026-12-13">오늘</time>',
  );
  await saved();
  await expect(rows.last()).toHaveText('그림참조문서오늘');
  await expect(rows.last().locator('img,a,script,style,time')).toHaveCount(0);
  expect(requests).toBe(0);
  step('일반 텍스트 붙여넣기와 분량 초과 보호');
  await add();
  await send('<strong>제목</strong>', '# 제목\r\n**그대로**', true);
  await saved();
  expect(await rows.last().textContent()).toBe('# 제목\n**그대로**');
  await expect(rows.last().locator('strong')).toHaveCount(0);
  await send('', '한'.repeat(21846));
  await expect(page.locator('.paste-notice')).toContainText('65,536');
  expect(await rows.last().textContent()).toBe('# 제목\n**그대로**');
  await add();
  await send('<b>가</b>나'.repeat(513), '서식이 너무 많으면 평문 사용');
  await saved();
  await expect(rows.last()).toHaveText('서식이 너무 많으면 평문 사용');
  step('문단 중간에 붙여넣은 직후 입력한 글자의 위치');
  await add();
  await rows.last().fill('앞뒤');
  await saved();
  await rows
    .last()
    .evaluate((el) => window.getSelection().collapse(el.querySelector('p').firstChild, 1));
  await send('<b>중간</b>');
  await page.keyboard.insertText('!');
  await saved();
  await page.reload();
  await saved();
  await expect(rows.last()).toHaveText('앞중간!뒤');
  await expect(rows.last().locator('strong')).toHaveText('중간');
  await expect(rows.nth(3).locator('strong')).toHaveCount(2);
  expect(await rows.nth(5).textContent()).toBe('# 제목\n**그대로**');
  await fileImport(page, url, step);
}
