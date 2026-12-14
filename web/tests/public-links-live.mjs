import { expect } from '@playwright/test';
import { isolateClipboard, trashAndRestore, upload } from './drive-browser.mjs';
import { sample as samplePdf } from './docs/pdf.mjs';

export async function publicLinks(owner, visitor, step) {
  await owner.evaluate(isolateClipboard);
  visitor.setDefaultTimeout(12000);
  const dialog = owner.getByRole('dialog');
  const click = (page, name) => page.getByRole('button', { name, exact: true }).click();
  const allow = dialog.getByRole('checkbox', { name: '다운로드 허용' });
  const download = visitor.getByRole('link', { name: '다운로드' });
  const alert = visitor.getByRole('alert');
  let originalRequests = 0;
  visitor.on('request', (request) => {
    if (new URL(request.url()).pathname.endsWith('/download')) originalRequests++;
  });

  async function publish(name, mime, bytes) {
    const { id } = await upload(owner, name, mime, bytes);
    await click(owner, name);
    await click(owner, '공개 링크');
    await expect(dialog.getByText('보기 전용 · 만료일 없음')).toBeVisible();
    await expect(allow).not.toBeChecked();
    await expect(dialog.locator('input:not([type=checkbox]), select')).toHaveCount(0);
    await click(dialog, '링크 만들기');
    await expect(dialog.locator('input:not([type=checkbox]):not([readonly]), select')).toHaveCount(
      0,
    );
    await click(dialog, '링크 복사');
    await expect(dialog.getByText('링크를 복사했습니다.')).toBeVisible();
    const address = await owner.evaluate(async () => navigator.clipboard.readText());
    // 주소·키는 오류 문구에 포함하지 않으며 복사한 주소가 시험 서버에 속하는지 확인한다.
    const local = new URL(owner.url()).origin;
    expect(address.startsWith(local + '/share#')).toBe(true);
    expect(address === (await dialog.getByLabel('공유 주소').inputValue())).toBe(true);
    await visitor.goto(address);
    await expect(visitor.getByRole('heading', { name, exact: true })).toBeVisible();
    const image = visitor.getByRole('img', { name, exact: true });
    await expect(image).toBeVisible();
    await expect(download).toHaveCount(0);
    await expect(visitor.locator('input, textarea, [contenteditable=true]')).toHaveCount(0);
    await expect(visitor.getByRole('button', { name: '편집' })).toHaveCount(0);
    expect(
      (await visitor.request.get(local + '/api/v1/drive/files/' + id + '/edit-content')).status(),
    ).toBe(401);
    const endpoint = local + '/api/v1/public/links/' + new URL(address).hash.slice(1);
    const get = (path) => visitor.request.get(endpoint + path);
    expect((await get('/download')).status()).toBe(403);
    return { address, image, get, id, name };
  }

  async function unavailable(link) {
    for (const path of ['', '/view', '/download']) {
      const response = await link.get(path);
      expect(response.status()).toBe(404);
      expect(response.headers()['content-disposition']).toBeUndefined();
      expect(await response.json()).toEqual({
        code: 'PUBLIC_LINK_UNAVAILABLE',
        message: '열 수 없는 링크입니다.',
        requestId: expect.stringMatching(/^[0-9a-f-]{36}$/),
      });
    }
    await visitor.reload();
    expect(visitor.url() === link.address).toBe(true);
    await expect(alert).toBeVisible();
    await expect(alert.locator('h1, p')).toHaveText([
      '이 링크를 열 수 없습니다.',
      '파일 소유자에게 새 링크를 요청해 주세요.',
    ]);
    await expect(visitor.getByRole('article')).toHaveCount(0);
    const body = await visitor.locator('body').textContent();
    expect(body.includes(link.name) || body.includes(new URL(link.address).hash.slice(1))).toBe(false);
    await expect(download).toHaveCount(0);
  }

  async function enableDownload(link) {
    await allow.click();
    await expect(allow).toBeChecked();
    await visitor.reload();
    await expect(download).toBeVisible();
    expect((await link.get('/download')).status()).toBe(200);
    await owner.keyboard.press('Escape');
  }

  async function expire(link, reason) {
    // 공개 주소는 브라우저 시험 안에만 두고 임시 서버에는 파일 ID만 전달한다.
    const origin = new URL(owner.url()).origin;
    const result = await owner.request.post(origin + '/api/test/expiry/' + link.id);
    expect(result.status()).toBe(200);
    expect(await result.text()).toBe(reason);
    await unavailable(link);
  }

  step('다운로드 금지 이미지 링크의 복사와 실제 WebP 축소본');
  const png = await owner.evaluate(() => {
    const canvas = document.createElement('canvas');
    canvas.width = 1600;
    canvas.height = 800;
    const ctx = canvas.getContext('2d');
    ctx.fillStyle = '#176cc0';
    ctx.fillRect(0, 0, 1600, 800);
    return canvas.toDataURL().split(',')[1];
  });
  const name = '시안.png';
  const picture = await publish(name, 'image/png', Buffer.from(png, 'base64'));
  await expect
    .poll(() =>
      picture.image.evaluate(
        (img) =>
          img.src.startsWith('data:image/webp;base64,') &&
          img.naturalWidth === 1280 &&
          img.naturalHeight === 640,
      ),
    )
    .toBe(true);
  expect(originalRequests).toBe(0);

  step('다운로드 허용 후 동일한 주소에서 원본 받기');
  await allow.click();
  await expect(allow).toBeChecked();
  await visitor.reload();
  await expect(download).toBeVisible();
  const [received] = await Promise.all([visitor.waitForEvent('download'), download.click()]);
  expect(await received.failure()).toBeNull();
  const stream = await received.createReadStream();
  const chunks = [];
  for await (const chunk of stream) chunks.push(chunk);
  expect(Buffer.concat(chunks).equals(Buffer.from(png, 'base64'))).toBe(true);
  await received.delete();
  await allow.click();
  await expect(allow).not.toBeChecked();
  await visitor.reload();
  await expect(picture.image).toBeVisible();
  await expect(download).toHaveCount(0);

  step('공개 파일을 휴지통에 옮긴 뒤 접근 차단과 복원 후 같은 주소 열람');
  await owner.keyboard.press('Escape');
  await trashAndRestore(owner, name, () => unavailable(picture));
  await visitor.reload();
  expect(visitor.url() === picture.address).toBe(true);
  await expect(picture.image).toBeVisible();
  await expect(download).toHaveCount(0);
  expect((await picture.get('/download')).status()).toBe(403);

  step('링크 중단·재개·삭제와 열람 불가 안내 일치');
  await click(owner, '공개 링크');
  await click(dialog, '링크 끄기');
  await expect(dialog.getByRole('button', { name: '링크 다시 켜기' })).toBeVisible();
  await unavailable(picture);
  await click(dialog, '링크 다시 켜기');
  await expect(dialog.getByLabel('공유 주소')).toBeVisible();
  await visitor.reload();
  await expect(picture.image).toBeVisible();
  await click(dialog, '링크 삭제');
  await click(dialog, '링크 삭제');
  await expect(dialog.getByRole('button', { name: '링크 만들기' })).toBeVisible();
  await unavailable(picture);
  await owner.keyboard.press('Escape');

  step('다운로드를 허용한 파일을 휴지통에 옮기고 30일 만료 후 같은 주소 차단');
  const trashed = await publish('보관.png', 'image/png', Buffer.from(png, 'base64'));
  await enableDownload(trashed);
  await click(owner, '휴지통으로 이동');
  const [removed] = await Promise.all([
    owner.waitForResponse('**/drive/items/' + trashed.id),
    click(dialog, '휴지통으로 이동'),
  ]);
  expect(removed.status()).toBe(204);
  await unavailable(trashed);
  await expire(trashed, 'trash');

  step('다운로드 금지 PDF의 첫 쪽과 둘째 쪽 렌더링 및 복귀');
  const baseline = originalRequests;
  const pdf = await publish('서비스 이용 현황.pdf', 'application/pdf', await samplePdf(owner));
  const displayed = () =>
    pdf.image.evaluate(
      (img) => img.complete && img.naturalWidth > 0 && img.src.startsWith('data:image/png;base64,'),
    );
  await expect.poll(displayed).toBe(true);
  const first = await pdf.image.getAttribute('src');
  if (process.env.PUBLIC_HEADER_SHOT)
    await visitor.screenshot({ path: process.env.PUBLIC_HEADER_SHOT, fullPage: true });
  await click(visitor, '다음 쪽');
  await expect(visitor.getByText('2쪽')).toBeVisible();
  await expect.poll(displayed).toBe(true);
  expect(first !== (await pdf.image.getAttribute('src'))).toBe(true);
  await click(visitor, '이전 쪽');
  await expect(visitor.getByText('1쪽')).toBeVisible();
  await expect.poll(displayed).toBe(true);
  expect(first === (await pdf.image.getAttribute('src'))).toBe(true);
  expect(originalRequests).toBe(baseline);

  step('좁은 화면의 언어 전환과 비회원 헤더 로그인 이동');
  await visitor.setViewportSize({ width: 360, height: 760 });
  await click(visitor, 'EN');
  for (const name of ['Categories', 'Switch apps', 'Sign in']) {
    await expect(visitor.getByRole('link', { name, exact: true })).toBeVisible();
  }
  expect(await visitor.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(
    true,
  );
  if (process.env.PUBLIC_MOBILE_SHOT)
    await visitor.screenshot({ path: process.env.PUBLIC_MOBILE_SHOT, fullPage: true });
  await click(visitor, '한국어');
  expect(await visitor.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(
    true,
  );
  for (const name of ['로그인', /NaruWorks/, '서비스 전환', '카테고리']) {
    await visitor.locator('header').getByRole('link', { name, exact: true }).click();
    await expect(visitor.getByRole('link', { name: 'Google로 로그인' })).toBeVisible();
    expect(
      await visitor.evaluate(
        () => location.pathname === '/login' && !location.search && !location.hash,
      ),
    ).toBe(true);
    await visitor.goto(pdf.address);
    await expect(pdf.image).toBeVisible();
  }

  step('소유자 탈퇴 보관 중 기존 PDF 링크의 보기 유지와 원본 차단');
  await enableDownload(pdf);
  await owner.goto(new URL('/profile', owner.url()).href);
  await owner.getByRole('link', { name: '계정 설정' }).click();
  await click(owner, '회원 탈퇴');
  const [withdrawn] = await Promise.all([
    owner.waitForResponse('**/api/v1/account'),
    click(owner, '탈퇴 확정'),
  ]);
  expect(withdrawn.status()).toBe(204);
  await expect(owner.getByText('회원 탈퇴가 완료되었습니다.')).toBeVisible();
  await visitor.reload();
  expect(visitor.url() === pdf.address).toBe(true);
  await expect.poll(displayed).toBe(true);
  expect(first === (await pdf.image.getAttribute('src'))).toBe(true);
  await expect(download).toHaveCount(0);
  for (const path of ['', '/view']) {
    const response = await pdf.get(path);
    expect(response.status()).toBe(200);
    expect((await response.json()).downloadAllowed).toBe(false);
  }
  const denied = await pdf.get('/download');
  expect(denied.status()).toBe(403);
  expect(denied.headers()['content-disposition']).toBeUndefined();
  expect(await denied.json()).toEqual({
    code: 'DOWNLOAD_FORBIDDEN',
    message: '이 링크는 화면 보기 전용이며 원본 파일을 내려받을 수 없습니다.',
    requestId: expect.stringMatching(/^[0-9a-f-]{36}$/),
  });

  step('소유자 탈퇴 30일 만료 후 기존 PDF 링크 차단');
  await expire(pdf, 'withdrawal');
}
