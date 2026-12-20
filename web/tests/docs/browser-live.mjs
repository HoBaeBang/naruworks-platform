import { visibility } from './visibility.mjs';
import { devices } from './devices.mjs';
import { concurrency } from './concurrency.mjs';
import { pages } from './pages.mjs';
import { synced } from './synced.mjs';
import { layout } from './layout.mjs';
import { toc } from './toc.mjs';
import { media } from './media.mjs';
import { bookmarks } from './bookmarks.mjs';
import { pdf } from './pdf.mjs';
import { images } from './images.mjs';
import { find } from './find.mjs';
import { attachments } from './attachments.mjs';
import { paste } from './paste.mjs';
import { markdown } from './markdown.mjs';
import { ranges } from './ranges.mjs';
import { sources } from './source.mjs';
import { tables } from './table.mjs';
import { mentions } from './mentions.mjs';
import { inline } from './inline.mjs';
import { content } from './content.mjs';
import { blocks } from './blocks.mjs';
import { readFileSync } from 'node:fs';
import { chromium, expect } from '@playwright/test';
import { createServer } from 'vite';
import { templates } from './templates.mjs';
import { presentation } from './presentation.mjs';

const input = JSON.parse(readFileSync(0, 'utf8'));
const vite = await createServer({
  logLevel: 'silent',
  cacheDir: input.templates
    ? 'node_modules/.vite-templates'
    : input.presentation
      ? 'node_modules/.vite-presentation'
      : input.tocSuite
        ? 'node_modules/.vite-toc'
        : input.mediaSuite
          ? 'node_modules/.vite-media'
          : input.editorSuite
            ? 'node_modules/.vite-editor'
            : undefined,
  envFile: false,
  server: {
    host: '127.0.0.1',
    port: 0,
    hmr: false,
    proxy: {
      '/api': { target: input.origin, ws: true, changeOrigin: false },
    },
  },
});
const sockets = [];
vite.httpServer.on('upgrade', (req, socket) => {
  if (req.url?.endsWith('/live')) sockets.push(socket);
});
await vite.listen();
const url = 'http://127.0.0.1:' + vite.httpServer.address().port;
const browser = await chromium.launch();
let stage = '초기화';
async function open(cookie, readOnly = false, observe, timezoneId) {
  const context = await browser.newContext({ locale: 'ko-KR', timezoneId, hasTouch: !!input.guides || !!input.treeFilter || !!input.memberViewer || input.wikiSuite || input.presentation || input.databaseMapSuite || input.databaseNoticesSuite || input.databaseScheduledSuite || input.databaseAutomationsSuite || input.databaseRowRepeatSuite || input.databaseRowTemplatesSuite || input.databaseSprintsSuite || input.databaseTasksSuite || input.databaseFeedSuite,
    ...(input.wikiSuite || input.databaseActionsSuite || input.databaseNoticesSuite || input.databaseScheduledSuite || input.databaseAutomationsSuite || input.databaseRowRepeatSuite || input.databaseRowTemplatesSuite || input.databaseSprintsSuite || input.databaseTasksSuite || input.databaseCalendarSuite ? { timezoneId: cookie === input.owner ? 'Asia/Seoul' : 'America/Los_Angeles' } : {}) });
  const [name, value] = cookie.split('=');
  await context.addCookies([{ name, value, url, httpOnly: true, sameSite: 'Lax' }]);
  const page = await context.newPage();
  page.setDefaultTimeout(12000);
  if (input.memberViewer || input.publicReading || input.readership || input.restoreParagraph || input.versions || input.driveOutline || input.rowConflictCopy || input.conflictCopy || input.reconnectEdits || input.formatSuggestions || input.textSuggestions || input.propertyThreads || input.rangeThreads || input.editorMentions || input.livePresence || input.liveCursors || input.pageReminder || input.commentMentions || input.pageSubscriptions || input.pageThreads || input.accessRequests || input.guides || input.respondent || input.publicForms) return page;
  if (input.recipient || input.publicLinks) {
    await page.goto(url + '/drive');
    return page;
  }
  if (observe) page.on('request', observe);
  if (readOnly || input.concurrency) {
    await page.goto(url + '/docs/' + input.doc);
    await expect(page.locator('output')).toHaveText(readOnly ? '보기 전용' : '저장됨');
    return page;
  }
  await page.goto(url + '/tests/docs/live.html#' + input.doc);
  await expect(page.locator('output')).toHaveText('저장됨', { timeout: 12000 });
  return page;
}
const block = (page, index = 0) => page.getByRole('textbox').nth(index);

async function compose(page, text) {
  await block(page).focus();
  const cdp = await page.context().newCDPSession(page);
  await cdp.send('Input.imeSetComposition', {
    text,
    selectionStart: text.length,
    selectionEnd: text.length,
  });
  return async (final) => {
    await cdp.send('Input.insertText', { text: final });
    await cdp.detach();
  };
}
async function run() {
  stage = '소유자와 편집자 세션';
  const owner = await open(input.owner);
  const guest = await open(input.guest);
  await expect.poll(() => sockets.length).toBe(2);
  stage = '같은 위치 한글 조합';
  const a = await compose(owner, '나');
  const b = await compose(guest, '바');
  await a('나루');
  await expect(owner.locator('output')).toHaveText('저장됨');
  // 상대방이 입력하는 도중 첫 승인이 실제 WebSocket을 통해 도착한 뒤 확정한다.
  await expect.poll(() => guest.evaluate(() => document.documentElement.dataset.remote)).toBe('1');
  await expect(block(guest)).toHaveText('바');
  await b('바다');
  for (const page of [owner, guest])
    await expect(block(page)).toHaveText('나루바다', { timeout: 10000 });
  stage = '실시간 연결 복구';
  sockets[1].destroy();
  await block(owner, 1).click();
  await owner.keyboard.insertText('다음 회의는 월요일입니다.');
  await expect.poll(() => sockets.length).toBeGreaterThan(2);
  await expect(block(guest, 1)).toHaveText('다음 회의는 월요일입니다.', { timeout: 10000 });
  stage = '서버가 승인한 요청의 응답 유실과 재전송';
  const attempts = [];
  await guest.route('**/changes', async (route) => {
    const change = route.request().postDataJSON();
    attempts.push(change.changeId);
    if (attempts.length === 1) {
      const res = await route.fetch();
      if (!res.ok()) throw Error('최초 저장 실패');
      await route.abort('failed');
    } else await route.continue();
  });
  await block(guest, 1).click();
  await guest.keyboard.press('End');
  await guest.keyboard.insertText(' 오전 10시');
  await expect.poll(() => attempts.length, { timeout: 10000 }).toBe(2);
  expect(new Set(attempts).size).toBe(1);
  await expect(guest.locator('output')).toHaveText('저장됨');
  await expect(block(owner, 1)).toHaveText('다음 회의는 월요일입니다. 오전 10시', {
    timeout: 10000,
  });
  if (process.env.DOCS_TEST_SCREENSHOT)
    await owner.screenshot({ path: process.env.DOCS_TEST_SCREENSHOT });
  stage = '재열기와 공유 회수';
  await guest.reload();
  await expect(block(guest)).toHaveText('나루바다');
  await expect(block(guest, 1)).toHaveText('다음 회의는 월요일입니다. 오전 10시');
  await expect(guest.locator('output')).toHaveText('저장됨');
  stage = '겹치는 교체 요청에서 미승인 원문 보존';
  await guest.unroute('**/changes');
  let delayed;
  await guest.route('**/changes', (route) => {
    delayed = route;
  });
  await block(guest).fill('보류한 문장');
  await expect.poll(() => Boolean(delayed)).toBe(true);
  await block(owner).fill('먼저 저장한 문장');
  await expect
    .poll(() => owner.evaluate(() => document.documentElement.dataset.remote), { timeout: 10000 })
    .toBe('5');
  await delayed.continue();
  await expect(guest.locator('output')).toHaveText('저장 보류');
  await expect(block(guest)).toHaveText('보류한 문장');
  stage = '보류 중 편집 권한 회수';
  const session = await owner.request.get(url + '/api/v1/auth/session');
  const res = await owner.request.delete(
    url + '/api/v1/drive/files/' + input.file + '/shares/' + input.member,
    {
      headers: { 'x-csrf-token': session.headers()['x-csrf-token'] },
    },
  );
  expect(res.status()).toBe(204);
  await expect(guest.locator('output')).toHaveText('연결 종료', { timeout: 10000 });
  await expect(block(guest)).toHaveCount(0);
  await expect(block(owner)).toHaveText('먼저 저장한 문장');
  stage = '홈에서 첫 문서 만들기 취소';
  await owner.goto(url + '/');
  const link = (name) => owner.getByRole('link', { name, exact: true });
  const click = (name) => owner.getByRole('button', { name, exact: true }).click();
  const shot = async (name) => {
    if (process.env.DOCS_ENTRY_SCREENSHOTS)
      await owner.screenshot({
        path: process.env.DOCS_ENTRY_SCREENSHOTS + '/' + name + '.png',
        fullPage: true,
      });
  };
  await link('나루닥스').click();
  await link('취소').click();
  const folder = async () => (await owner.request.get(url + '/api/v1/docs/storage-folder')).json();
  expect((await folder()).folderId).toBeNull();
  stage = '기본 폴더에 새 문서 생성';
  await link('나루닥스').click();
  const title = owner.getByRole('textbox', { name: '문서 제목' });
  await title.fill('주간 회의');
  await shot('create');
  await click('문서 만들기');
  await expect(owner.locator('output')).toHaveText('저장됨');
  const address = owner.url();
  const original = (await folder()).folderId;
  expect(original).toBeTruthy();
  stage = '제목 저장과 본문 줄바꿈';
  await title.fill('주간 회의 노트');
  await click('제목 저장');
  await expect(owner.getByRole('button', { name: '제목 저장' })).toHaveCount(0);
  const body = owner.locator('.ProseMirror');
  await body.click();
  await owner.keyboard.insertText('이번 주에는 첫 문서를 함께 작성합니다.');
  await owner.keyboard.press('Shift+Enter');
  await owner.keyboard.insertText('금요일까지 각자 맡은 내용을 채워 주세요.');
  await expect(owner.locator('output')).toHaveText('저장됨');
  const snapshot = async () =>
    (await owner.request.get(url + '/api/v1/docs/documents/' + address.split('/').pop())).json();
  const saved = await snapshot();
  expect(saved.blocks[0].text).toBe(
    '이번 주에는 첫 문서를 함께 작성합니다.\n금요일까지 각자 맡은 내용을 채워 주세요.',
  );
  stage = '승인된 문서 복원 ZIP 받기';
  const backup = owner.getByRole('button', { name: '복원 ZIP' });
  await expect(backup).toBeEnabled();
  await expect
    .poll(
      async () => {
        const response = await owner.request.get(
          url + '/api/v1/drive/files/' + saved.driveFileId + '/download',
        );
        return response.status();
      },
      { timeout: 12000 },
    )
    .toBe(200);
  const [download] = await Promise.all([owner.waitForEvent('download'), backup.click()]);
  expect(download.suggestedFilename()).toBe('주간 회의 노트.naru-meta.zip');
  expect(await download.failure()).toBeNull();
  await shot('editor');
  stage = '새 폴더 생성과 기본 위치 변경';
  await owner.goto(url + '/docs');
  await owner.locator('.doc-location').click();
  await click('새 폴더');
  await owner.getByRole('textbox', { name: '폴더 이름' }).fill('프로젝트');
  await click('만들기');
  await click('프로젝트');
  await click('이 폴더 사용');
  await expect(title).toBeVisible();
  expect((await folder()).folderId).not.toBe(original);
  await title.fill('두 번째 문서');
  await click('문서 만들기');
  await expect(owner.locator('output')).toHaveText('저장됨');
  await blocks(owner, (label) => {
    stage = label;
  });
  stage = '확장 블록 검증 문서 만들기';
  await owner.goto(url + '/docs');
  await title.fill('출시 준비 회의');
  await click('문서 만들기');
  await expect(owner.locator('output')).toHaveText('저장됨');
  await content(owner, (label) => {
    stage = label;
  });
  stage = '서식 검증 문서 만들기';
  await owner.goto(url + '/docs');
  await title.fill('정식 출시 안내');
  await click('문서 만들기');
  await expect(owner.locator('output')).toHaveText('저장됨');
  await inline(owner, (label) => {
    stage = label;
  });
  stage = '멘션 검증 문서 만들기';
  await owner.goto(url + '/docs');
  await title.fill('프로젝트 일정 공유');
  await click('문서 만들기');
  await expect(owner.locator('output')).toHaveText('저장됨');
  await mentions(owner, (label) => {
    stage = label;
  });
  stage = '드라이브에서 기존 위치의 같은 문서 재열기';
  await link('내 드라이브').click();
  await link('naru-docs').click();
  await link('주간 회의 노트').click();
  await expect(owner).toHaveURL(address);
  await expect(title).toHaveValue(saved.title);
  await expect(body).toHaveText(saved.blocks[0].text);
  expect(await snapshot()).toEqual(saved);
  await owner.setViewportSize({ width: 390, height: 844 });
  await expect(owner.locator('output')).toHaveText('저장됨');
  expect(await owner.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await shot('mobile');
  stage = '열린 문서에서 테마와 언어 변경';
  await click('회원 메뉴');
  await click('어둡게');
  await expect(owner.locator('html')).toHaveAttribute('data-theme', 'dark');
  await click('EN');
  await expect(owner.locator('output')).toHaveText('Saved');
  await expect(body).toHaveText(saved.blocks[0].text);
  await owner.reload();
  await expect(owner.locator('output')).toHaveText('Saved');
  await expect(owner.locator('html')).toHaveAttribute('data-theme', 'dark');
  await expect(body).toHaveText(saved.blocks[0].text);
  await click('More document tools');
  stage = '실제 편집 화면의 저장 중 표시와 응답 유실 복구';
  const resend = [];
  let firstRequest;
  await owner.route('**/changes', async (route) => {
    resend.push(route.request().postDataJSON().changeId);
    if (resend.length === 1) firstRequest = route;
    else await route.continue();
  });
  await body.fill('자동 재시도 후에도 한 번만 저장합니다.');
  await expect.poll(() => Boolean(firstRequest)).toBe(true);
  await expect(owner.locator('output')).toHaveText('Saving');
  await expect(owner.getByRole('button', { name: 'Backup ZIP' })).toBeDisabled();
  expect((await firstRequest.fetch()).ok()).toBe(true);
  await firstRequest.abort('failed');
  await expect(owner.locator('output')).toHaveText('Saved', { timeout: 10000 });
  expect(resend).toHaveLength(2);
  expect(resend[1]).toBe(resend[0]);
  expect((await snapshot()).headSeq).toBe(saved.headSeq + 1);
  await owner.unroute('**/changes');
  stage = '편집 화면의 충돌 보류 중 복원 ZIP 비활성화';
  await owner.route('**/changes', (r) =>
    r.fulfill({ status: 409, json: { code: 'DOC_RESYNC_REQUIRED' } }),
  );
  await body.fill('저장 보류 중 원문');
  await expect(owner.locator('output')).toHaveText('Save paused');
  await expect(owner.getByRole('button', { name: 'Backup ZIP' })).toBeDisabled();
  await expect(body).toHaveText('저장 보류 중 원문');
  expect((await snapshot()).headSeq).toBe(saved.headSeq + 1);
}
try {
  const step = (label) => {
    stage = label;
  };
  const address = url + '/docs/' + input.doc;
  const reader = (track) => open(input.guest, true, track);
  if (input.guides) {
    const { gettingStarted } = await import('./getting-started.mjs');
    await gettingStarted(await open(input.guides[0]), await open(input.guides[1]), url, step);
  } else if (input.visibility) {
    await visibility(browser, url, input, step);
  } else if (input.publicLinks) {
    const { publicLinks } = await import('../public-links-live.mjs');
    const visitor = await browser.newContext({ locale: 'ko-KR' });
    await publicLinks(await open(input.owner), await visitor.newPage(), (label) => {
      stage = label;
    });
  } else if (input.propertyThreads) {
    const { propertyThreads } = await import('./property-threads.mjs');
    await propertyThreads(await open(input.owner), await open(input.guest), address, step);
  } else if (input.formatSuggestions) {
    const { formatSuggestions } = await import('./format-suggestions.mjs');
    await formatSuggestions(await open(input.owner), await open(input.guest), address, step);
  } else if (input.textSuggestions) {
    const { textSuggestions } = await import('./text-suggestions.mjs');
    await textSuggestions(await open(input.owner), await open(input.guest), address, step);
  } else if (input.rangeThreads) {
    const { rangeThreads } = await import('./range-threads.mjs');
    await rangeThreads(await open(input.owner), await open(input.guest), address, step);
  } else if (input.liveCursors) {
    const { liveCursors } = await import('./cursors.mjs');
    await liveCursors(await open(input.owner), await open(input.guest), await open(input.guest), address, step);
  } else if (input.livePresence) {
    const { livePresence } = await import('./presence.mjs');
    await livePresence(await open(input.owner), await open(input.guest), await open(input.guest), address, step);
  } else if (input.pageReminder) {
    const { pageReminder } = await import('./page-reminder.mjs');
    await pageReminder(
      await open(input.owner),
      await open(input.guest, false, undefined, 'Asia/Seoul'),
      await open(input.guest, false, undefined, 'America/New_York'),
      address, step,
    );
  } else if (input.editorMentions) {
    const { editorMentions } = await import('./editor-mentions.mjs');
    await editorMentions(await open(input.owner), await open(input.guest), await open(input.owner), address, step);
  } else if (input.commentMentions) {
    const { commentMentions } = await import('./comment-mentions.mjs');
    await commentMentions(await open(input.owner), await open(input.guest), await open(input.guest), address, step);
  } else if (input.pageSubscriptions) {
    const { pageSubscriptions } = await import('./page-subscriptions.mjs');
    await pageSubscriptions(await open(input.owner), await open(input.guest), await open(input.guest), address, step);
  } else if (input.pageThreads) {
    const { pageThreads } = await import('./page-threads.mjs');
    await pageThreads(await open(input.owner), await open(input.guest), address, step);
  } else if (input.accessRequests) {
    const { accessRequests } = await import('./access-requests.mjs');
    await accessRequests(await open(input.owner), await open(input.guest), await open(input.guest), address, step);
  } else if (input.reviewAccess) {
    const { reviewAccess } = await import('./review-access.mjs');
    await reviewAccess(await open(input.owner), await open(input.guest), await open(input.guest), address, input.recipient, step);
  } else if (input.recipient) {
    const { memberSharing } = await import('../member-sharing-live.mjs');
    await memberSharing(await open(input.owner), await open(input.guest), input.recipient, (label) => {
      stage = label;
    });
  } else if (input.devices) {
    await devices(browser, url, input, sockets, step);
  } else if (input.concurrency) {
    await concurrency(await open(input.owner), await open(input.guest), input, step);
  } else if (input.databaseAssigneesSuite) {
    const { databaseAssignees } = await import('./database-assignees.mjs');
    await databaseAssignees(await open(input.owner), await open(input.guest), address, step);
  } else if (input.databaseRecordsSuite) {
    const { databaseRecords } = await import('./database-records.mjs');
    await databaseRecords(await open(input.owner), await open(input.guest), address, step);
  } else if (input.databaseFilesSuite) {
    const { databaseFiles } = await import('./database-files.mjs');
    await databaseFiles(await open(input.owner), await open(input.guest), address, step);
  } else if (input.databaseCalculationsSuite) {
    const { databaseCalculations } = await import('./database-calculations.mjs');
    await databaseCalculations(await open(input.owner), await open(input.guest), address, step);
  } else if (input.databaseDashboardSuite) {
    const { databaseDashboard } = await import('./database-dashboard.mjs');
    await databaseDashboard(await open(input.owner), await open(input.guest), address, step);
  } else if (input.publicForms) {
    const { publicForms } = await import('./public-forms.mjs');
    const guest = await browser.newContext({ locale: 'ko-KR', colorScheme: 'dark', hasTouch:true, viewport:{width:390,height:844} });
    await publicForms(await open(input.owner), await guest.newPage(), address, step);
  } else if (input.respondent) {
    const { databaseForms } = await import('./database-forms.mjs');
    await databaseForms(await open(input.owner), await open(input.guest), await open(input.respondent), address, step);
  } else if (input.chartCreatorSuite) {
    const { chartCreator } = await import('./chart-creator.mjs');
    await chartCreator(await open(input.owner), await open(input.guest), address, step);
  } else if (input.wikiSuite) {
    const { wiki } = await import('./wiki.mjs');
    await wiki(await open(input.owner), await open(input.guest), address, step, input.file, input.member);
  } else if (input.databaseNoticesSuite) {
    const { databaseNotices } = await import('./database-notices.mjs');
    await databaseNotices(await open(input.owner), await open(input.guest), await open(input.guest), address, step);
  } else if (input.databaseScheduledSuite) {
    const { databaseScheduled } = await import('./database-scheduled.mjs');
    await databaseScheduled(await open(input.owner), await open(input.guest), address, step);
  } else if (input.databaseAutomationsSuite) {
    const { databaseAutomations } = await import('./database-automations.mjs');
    await databaseAutomations(await open(input.owner), await open(input.guest), address, step);
  } else if (input.databaseRowRepeatSuite) {
    const { databaseRowRepeat } = await import('./database-row-repeat.mjs');
    await databaseRowRepeat(await open(input.owner), await open(input.guest), address, step);
  } else if (input.databaseRowTemplatesSuite) {
    const { databaseRowTemplates } = await import('./database-row-templates.mjs');
    await databaseRowTemplates(await open(input.owner), await open(input.guest), address, step);
  } else if (input.databaseSprintsSuite) {
    const { databaseSprints } = await import('./database-sprints.mjs');
    await databaseSprints(await open(input.owner), await open(input.guest), address, step);
  } else if (input.databaseTasksSuite) {
    const { databaseTasks } = await import('./database-tasks.mjs');
    await databaseTasks(await open(input.owner), await open(input.guest), address, step);
  } else if (input.databaseFeedSuite) {
    const { databaseFeed } = await import('./database-feed.mjs');
    await databaseFeed(await open(input.owner), await open(input.guest), address, step);
  } else if (input.databaseMapSuite) {
    const { databaseMap } = await import('./database-map.mjs');
    await databaseMap(await open(input.owner), await open(input.guest), address, step);
  } else if (input.databaseChartsSuite) {
    const { databaseCharts } = await import('./database-charts.mjs');
    await databaseCharts(await open(input.owner), await open(input.guest), address, step);
  } else if (input.databaseCalendarSuite) {
    const { databaseCalendar } = await import('./database-calendar.mjs');
    await databaseCalendar(await open(input.owner), await open(input.guest), address, step);
  } else if (input.databaseCardsSuite) {
    const { databaseCards } = await import('./database-cards.mjs');
    await databaseCards(await open(input.owner), await open(input.guest), address, step);
  } else if (input.databaseGroupsSuite) {
    const { databaseGroups } = await import('./database-groups.mjs');
    await databaseGroups(await open(input.owner), await open(input.guest), address, step);
  } else if (input.databaseViewsSuite) {
    const { databaseViews } = await import('./database-views.mjs');
    await databaseViews(await open(input.owner), await open(input.guest), address, step);
  } else if (input.databaseActionsSuite) {
    const { databaseActions } = await import('./database-actions.mjs');
    await databaseActions(await open(input.owner), await open(input.guest), address, step);
  } else if (input.databaseRelationsSuite) {
    const { databaseRelations } = await import('./database-relations.mjs');
    await databaseRelations(await open(input.owner), await open(input.guest), address, step);
  } else if (input.databaseSourcesSuite) {
    const { databaseSources } = await import('./database-sources.mjs');
    await databaseSources(await open(input.owner), await open(input.guest), address, step);
  } else if (input.databaseInlineSuite) {
    const { databaseInline } = await import('./database-inline.mjs');
    await databaseInline(await open(input.owner), await open(input.guest), address, step);
  } else if (input.databaseOrderSuite) {
    const { databaseOrder } = await import('./database-order.mjs');
    await databaseOrder(await open(input.owner), await open(input.guest), address, step);
  } else if (input.databaseLocationsSuite) {
    const { databaseLocations } = await import('./database-locations.mjs');
    await databaseLocations(await open(input.owner), await open(input.guest), address, step);
  } else if (input.databaseFieldsSuite) {
    const { databaseFields } = await import('./database-fields.mjs');
    await databaseFields(await open(input.owner), await open(input.guest), address, step);
  } else if (input.databaseOptionsSuite) {
    const { databaseOptions } = await import('./database-options.mjs');
    await databaseOptions(await open(input.owner), await open(input.guest), address, step);
  } else if (input.restoreParagraph) {
    const { restoreParagraph } = await import('./restore-paragraph.mjs');
    await restoreParagraph(await open(input.owner), await open(input.guest), address, step);
  } else if (input.memberViewer) {
    const { retainedView } = await import('./retained-view.mjs');
    const guest = await open(input.guest);
    await retainedView(await open(input.owner), guest, await open(input.memberViewer), url, step, async () => {
      const other = await open(input.otherDevice);
      await guest.context().addCookies(await other.context().cookies());
    }, input.screenView && { ...input.screenView, doc: input.doc, file: input.file, guest: input.member });
  } else if (input.publicReading) {
    const { publicReading } = await import('./public-reading.mjs');
    const owner = await open(input.owner);
    await publicReading(owner, await open(input.guest), browser, address, step, async () => {
      const other = await open(input.otherDevice);
      await owner.context().addCookies(await other.context().cookies());
    });
  } else if (input.readership) {
    const { readership } = await import('./readership.mjs');
    const owner = await open(input.owner);
    await readership(owner, await open(input.guest), address, input.file, input.member, step, async () => {
      const other = await open(input.otherDevice);
      await owner.context().addCookies(await other.context().cookies());
    });
  } else if (input.versions) {
    const { versions } = await import('./versions.mjs');
    const owner = await open(input.owner);
    await versions(owner, await open(input.guest), address, step, async () => {
      const other = await open(input.otherDevice);
      await owner.context().addCookies(await other.context().cookies());
    });
  } else if (input.treeTransition) {
    const { treeTransition } = await import('./tree-transition.mjs');
    const owner = await open(input.owner);
    await treeTransition(owner, await open(input.guest), url, input, step, async () => {
      const other = await open(input.otherDevice);
      await owner.context().addCookies(await other.context().cookies());
    });
  } else if (input.treeFilter) {
    const { treeFilter } = await import('./tree-filter.mjs');
    await treeFilter(await open(input.owner), await open(input.guest), url, input.treeFilter, input.driveOutline, input.member, step);
  } else if (input.driveOutline) {
    const { driveOutline } = await import('./drive-outline.mjs');
    const owner = await open(input.owner);
    await driveOutline(owner, await open(input.guest), url, input.driveOutline, input.member, step, async () => {
      const other = await open(input.otherDevice);
      await owner.context().addCookies(await other.context().cookies());
    });
  } else if (input.rowConflictCopy) {
    const { rowConflictCopy } = await import('./row-conflict-copy.mjs');
    await rowConflictCopy(await open(input.owner), await open(input.guest), address, step);
  } else if (input.conflictCopy) {
    const { conflictCopy } = await import('./conflict-copy.mjs');
    await conflictCopy(await open(input.owner), await open(input.guest), address, step);
  } else if (input.reconnectEdits) {
    const { reconnectEdits } = await import('./reconnect-edits.mjs');
    await reconnectEdits(await open(input.owner), await open(input.guest), address, step);
  } else if (input.databaseRowsSuite) {
    const { databaseRows } = await import('./database-rows.mjs');
    await databaseRows(await open(input.owner), await open(input.guest), address, step);
  } else if (input.databaseColumnsSuite) {
    const { databaseColumns } = await import('./database-columns.mjs');
    await databaseColumns(await open(input.owner), await open(input.guest), address, step);
  } else if (input.databaseAccessSuite) {
    const { databaseAccess } = await import('./database-access.mjs');
    await databaseAccess(await open(input.owner), await open(input.guest), address, step, input.file, input.member);
  } else if (input.databaseCopySuite) {
    const { databaseCopy } = await import('./database-copy.mjs');
    await databaseCopy(
      await open(input.owner),
      address,
      step,
      () => open(input.guest, true),
      () => open(input.owner),
    );
  } else if (input.structureSuite) {
    const { structure } = await import('./structure.mjs');
    await structure(
      await open(input.owner),
      address,
      step,
      () => open(input.guest, true),
      () => open(input.owner),
    );
  } else if (input.propertiesSuite) {
    const { properties } = await import('./properties.mjs');
    await properties(
      await open(input.owner),
      address,
      step,
      () => open(input.guest, true),
      () => open(input.owner),
    );
  } else if (input.databaseSuite) {
    const { database } = await import('./database.mjs');
    await database(await open(input.owner), address, step, () => open(input.guest, true));
  } else if (input.pagesSuite) {
    await pages(
      await open(input.owner),
      address,
      step,
      () => open(input.guest, true),
      input.file,
      input.member,
      () => open(input.owner),
    );
  } else if (input.mediaSuite) {
    // 첨부 검사를 편집기 검사와 분리한다. 공유 권한 변경은 마지막에 한다.
    const owner = await open(input.owner);
    await attachments(owner, url, step);
    await pdf(owner, address, step, reader);
    await images(owner, address, step, reader);
    step('미디어 검색을 위한 빈 문단 준비');
    await owner.locator('.ProseMirror').first().fill('');
    await expect(owner.locator('output')).toHaveText('저장됨');
    await media(owner, address, step, reader, async () => {
      const session = await owner.request.get(url + '/api/v1/auth/session');
      const res = await owner.request.put(
        url + '/api/v1/drive/files/' + input.file + '/shares/' + input.member,
        {
          headers: { 'x-csrf-token': session.headers()['x-csrf-token'] },
          data: { role: 'view', downloadAllowed: false },
        },
      );
      expect(res.ok()).toBe(true);
    });
  } else if (input.syncedSuite) {
    await synced(await open(input.owner),url + '/docs/' + input.doc,step,()=>open(input.guest,true));
  } else if (input.layoutSuite) {
    await layout(await open(input.owner),url + '/docs/' + input.doc,step,()=>open(input.guest,true));
  } else if (input.tocSuite) {
    const owner = await open(input.owner);
    // 새 문서에서 시작하는 독립 검사를 이 묶음에 배정해 편집기 검사 시간을 나눈다.
    for (const [name, verify] of [
      ['출시 전 점검표', tables],
      ['출시 준비 · 진행률 계산과 검토 절차', sources],
      ['첫 화면 개편 회의록', ranges],
    ]) {
      step(name + ' 검증 문서 만들기');
      await owner.goto(url + '/docs');
      await owner.getByRole('textbox', { name: '문서 제목' }).fill(name);
      await owner.getByRole('button', { name: '문서 만들기', exact: true }).click();
      await expect(owner.locator('output')).toHaveText('저장됨');
      await verify(owner, step);
    }
    await toc(owner, url + '/docs/' + input.doc, step, () => open(input.guest, true));
  } else if (input.editorSuite) {
    const owner = await open(input.owner);
    await bookmarks(owner, address, step, reader);
    await find(owner, address, step, reader);
    await markdown(owner, url, step);
    await paste(owner, url, step);
  } else if (input.templates) {
    await templates(await open(input.owner), url, (label) => {
      stage = label;
    });
  } else if (input.presentation) {
    await presentation(
      await open(input.owner),
      url,
      input,
      (label) => {
        stage = label;
      },
      () => open(input.guest, true),
      () => sockets.at(-1).destroy(),
    );
  } else await run();
} catch (error) {
  console.error(
    '실패한 단계',
    stage,
    error.name,
    error.stack?.match(
      /(?:format-suggestions|text-suggestions|property-threads|range-threads|presence|cursors|page-reminder|editor-mentions|comment-mentions|page-subscriptions|page-threads|access-requests|review-access|public-forms|database-forms|getting-started|adaptive-tree|mobile-nav|mobile-input|mobile-database|fold-table|fold-reflow|visibility|public-links-live|drive-browser|member-sharing-live|devices|public-reading|retained-view|readership|restore-paragraph|versions|tree-filter|tree-transition|drive-outline|row-conflict-copy|conflict-copy|reconnect-edits|concurrency|page-state|pages|database|database-notices|database-scheduled|database-automations|database-row-repeat|database-options|database-fields|database-locations|database-files|database-sources|database-relations|database-dashboard|chart-creator|wiki|database-feed|database-map|database-charts|database-calendar|database-cards|database-groups|database-views|database-actions|database-calculations|database-inline|database-order|database-records|database-assignees|database-rows|database-columns|database-access|database-copy|properties|structure|synced|layout|toc|media|bookmarks|pdf|images|find|attachments|paste|markdown|ranges|source|table|mentions|inline|content|history|nesting|selection|blocks|templates|presentation|browser-live)\.mjs:\d+/g,
    ),
  );
  process.exitCode = 1;
} finally {
  await browser.close();
  await vite.close();
}
