import { expect } from '@playwright/test';
import { readFileSync } from 'node:fs';

// Chromium으로 실제 두 쪽짜리 첨부를 만든다. 외부 파일이나 네트워크는 사용하지 않는다.
export async function sample(page) {
  const print = await page.context().newPage();
  const slides = [
    ['주간 방문자', '1,840명', '지난주보다 12% 증가', [39, 58, 47, 68, 78, 62, 85]],
    ['신규 가입자', '126명', '지난주보다 5% 증가', [33, 64, 55, 44, 85, 70, 58]],
  ];
  await print.setContent(
    `<style>
    @page { size: 800px 420px; margin: 0 }
    body { margin:0; color:#142e52; font:20px sans-serif }
    section { padding:46px 54px; break-after:page }
    header { display:flex; justify-content:space-between; color:#3566cd; font-weight:700 }
    article { display:flex; align-items:center; justify-content:space-between; margin-top:52px }
    strong { display:block; font-size:54px; margin:8px 0 }
    small { color:#087657 }
    figure { display:flex; margin:0; gap:12px; text-align:center; font-size:16px }
    i { display:block; width:38px; margin:0 0 10px; border-radius:6px;
        background:linear-gradient(to top,#98baff var(--value),#eff4fc var(--value)) }
    div:last-child i { background:linear-gradient(to top,#326add var(--value),#eff4fc var(--value)) }
    i { height:180px }
  </style>` +
      slides
        .map(
          ([title, value, delta, bars], index) =>
            `<section><header>12월 첫째 주 &nbsp; / &nbsp; 서비스 이용 현황 <span>0${index + 1}</span></header>
      <article><aside>${title}<strong>${value}</strong><small>${delta}</small></aside>
        <figure>${bars.map((n, i) => `<div><i style="--value:${n}%"></i>${'월화수목금토일'[i]}</div>`).join('')}</figure>
      </article></section>`,
        )
        .join(''),
  );
  const data = await print.pdf({ printBackground: true, preferCSSPageSize: true });
  await print.close();
  return data;
}

export async function pdf(page, address, step, reader) {
  const button = (name) => page.getByRole('button', { name, exact: true });
  const saved = () => expect(page.locator('output')).toHaveText('저장됨', { timeout: 10000 });
  const figure = page.locator('.doc-pdf');
  const visible = (target, number) =>
    expect(target.getByRole('img', { name: name + ' · ' + number + '쪽' })).toBeVisible();
  const shot = async (file) => {
    if (process.env.PDF_SHOTS)
      await page.screenshot({ path: process.env.PDF_SHOTS + '/' + file + '.png', fullPage: true });
  };
  const requests = [];
  const track = (req) => {
    if (req.method() === 'GET' && /\/attachments\/[^/]+$/.test(req.url())) requests.push(req);
  };
  const name = '서비스 이용 현황.pdf';
  step('PDF 첨부와 첫 쪽 표시');
  page.on('request', track);
  const buffer = await sample(page);
  await page.setViewportSize({ width: 1280, height: 900 });
  await page.goto(address);
  await saved();
  await page.getByRole('textbox', { name: '문서 제목' }).fill('12월 첫째 주 운영 회의');
  await button('제목 저장').click();
  await expect(button('제목 저장')).toHaveCount(0);
  const body = page.locator('.ProseMirror').first();
  await body.fill('방문자 수와 신규 가입자 수를 비교하고 다음 주 운영 계획을 정합니다.');
  await saved();
  await page.locator('.block-handle').first().click();
  const picker = page.waitForEvent('filechooser');
  await page.getByRole('menuitem', { name: '파일 첨부' }).click();
  await (await picker).setFiles({ name, buffer, mimeType: 'application/pdf' });
  await saved();
  await visible(figure, 1);
  await expect(button('이전 쪽')).toBeDisabled();
  await expect(figure).toContainText('1 / 2쪽');
  await shot('desktop');

  step('보기 전용 탭의 독립적인 쪽 이동과 동기화');
  const guest = await reader(track);
  const other = guest.locator('.doc-pdf');
  await visible(other, 1);
  await guest.getByRole('button', { name: '다음 쪽' }).click();
  await visible(other, 2);
  await visible(figure, 1);
  await body.fill('요일별 방문자와 신규 가입자 수를 함께 확인합니다.');
  await saved();
  await expect(guest.locator('.ProseMirror').first()).toHaveText(await body.innerText());
  await visible(other, 2);
  await guest.close();

  step('쪽 이동 중 로딩과 변환 실패, 원본 요청 없이 재시도');
  const second = '**/preview/pdf?page=2';
  let route;
  await page.route(
    second,
    (request) => {
      route = request;
    },
    { times: 1 },
  );
  await button('다음 쪽').click();
  await expect.poll(() => Boolean(route)).toBe(true);
  await expect(figure.getByRole('status')).toContainText('불러오는 중');
  await expect(button('다음 쪽')).toBeDisabled();
  await route.fulfill({ status: 422 });
  await expect(figure.getByRole('status')).toContainText('표시할 수 없습니다');
  await visible(figure, 1);
  await button('PDF 다시 시도').click();
  await visible(figure, 2);
  await expect(button('다음 쪽')).toBeDisabled();
  await button('이전 쪽').click();
  await visible(figure, 1);

  step('모바일 재열기, 두 번째 쪽과 명시적 원본 다운로드');
  await page.setViewportSize({ width: 390, height: 844 });
  await page.reload();
  await saved();
  await visible(figure, 1);
  await button('다음 쪽').click();
  await visible(figure, 2);
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await shot('mobile');
  expect(requests).toHaveLength(0);
  const [download] = await Promise.all([
    page.waitForEvent('download'),
    button(name + ' 다운로드').click(),
  ]);
  expect(readFileSync(await download.path()).equals(buffer)).toBe(true);

  step('접근 거부 시 기존 쪽과 다운로드 숨김');
  await page.route('**/preview/pdf?page=1', (r) => r.fulfill({ status: 404 }), { times: 1 });
  await button('이전 쪽').click();
  await expect(figure.getByRole('status')).toContainText('접근 권한');
  await expect(figure.locator('img')).toHaveCount(0);
  await expect(button(name + ' 다운로드')).toHaveCount(0);
  expect(requests).toHaveLength(1);
  page.off('request', track);
  await page.locator('.doc-block[data-kind="attachment"] .block-handle').click();
  await page.getByRole('menuitem', { name: '삭제', exact: true }).click();
  await expect(figure).toHaveCount(0);
  await saved();
}
