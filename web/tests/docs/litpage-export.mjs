// 저장소에 포함된 Litpage 내보내기의 호환성 한계를 합성 데이터로 확인한다.
import assert from 'node:assert/strict';
import { randomUUID, createHash } from 'node:crypto';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';

test('Markdown·CSV에서 원본 레코드가 추가로 필요한 항목과 첨부 해시를 대조한다', async (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'naru-compat-'));
  process.env.NC_DATA_DIR = dir;
  process.env.NC_DB = ':memory:';
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const { db, putRecord } = await import('../../../services/litpage/apps/server/src/db.ts');
  t.after(() => db.close());
  const { exportTree } =
    await import('../../../services/litpage/apps/server/src/content/render.ts');
  const userId = randomUUID();
  const space = randomUUID();
  const root = randomUUID();
  const ids = new Map();
  function id(key) {
    if (!ids.has(key)) ids.set(key, randomUUID());
    return ids.get(key);
  }
  function put(table, key, body) {
    putRecord(table, {
      id: id(key),
      version: 1,
      alive: true,
      space_id: space,
      created_time: 1,
      last_edited_time: 1,
      created_by_id: userId,
      last_edited_by_id: userId,
      parent_id: root,
      parent_table: 'block',
      ...body,
    });
  }
  const keys = ['plain', 'chart', 'tab', 'synced', 'button', 'file', 'database'];
  putRecord('block', {
    id: root,
    type: 'page',
    alive: true,
    version: 1,
    space_id: space,
    parent_id: space,
    parent_table: 'space',
    content: keys.map(id),
    properties: { title: [['프로젝트']] },
    permissions: [{ type: 'user_permission', user_id: userId, role: 'editor' }],
  });
  put('block', 'plain', { type: 'text', properties: { title: [['기본 문단']] } });
  put('block', 'chart', {
    type: 'code',
    properties: { title: [['graph LR\nA-->B']], language: [['Mermaid']] },
  });
  put('block', 'tab', { type: 'tab', content: [id('label')] });
  put('block', 'label', {
    type: 'text',
    parent_id: id('tab'),
    content: [id('inside')],
    properties: { title: [['첫 번째 탭']] },
  });
  put('block', 'inside', {
    type: 'text',
    parent_id: id('label'),
    properties: { title: [['탭 안의 문단']] },
  });
  put('block', 'synced', { type: 'transclusion_container', content: [id('original')] });
  put('block', 'original', {
    type: 'text',
    parent_id: id('synced'),
    properties: { title: [['공유 문단']] },
  });
  put('block', 'button', {
    type: 'button',
    properties: { title: [['작업 실행']] },
    format: { button_automation: { actions: [] } },
  });
  const source = '/files/' + id('attachment') + '/sample.txt';
  const bytes = Buffer.from('첨부 원본');
  put('block', 'file', { type: 'file', properties: { source: [[source]] } });
  put('block', 'database', {
    type: 'collection_view',
    collection_id: id('data'),
    view_ids: [id('board')],
  });
  put('collection', 'data', {
    name: [['할 일']],
    parent_id: id('database'),
    schema: { title: { type: 'title', name: '업무' } },
  });
  put('collection_view', 'board', {
    type: 'board',
    parent_id: id('database'),
    name: '업무 보드',
    format: {},
  });
  put('block', 'row', {
    type: 'page',
    parent_table: 'collection',
    parent_id: id('data'),
    properties: { title: [['자료 정리']] },
  });
  const { files } = exportTree(root, {
    format: 'markdown',
    userId,
    includeFiles: true,
    includeSubpages: true,
    canRead: (key) => key === root || [...ids.values()].includes(key),
    readUpload: (url) => (url === source ? { name: 'sample.txt', data: bytes } : null),
  });
  const read = (ext) => files.find((file) => file.path.endsWith(ext))?.data;
  const markdown = read('.md');
  assert.ok(
    markdown.includes('기본 문단') && markdown.includes('mermaid') && markdown.includes('A-->B'),
  );
  assert.ok(markdown.includes('공유 문단') && !markdown.includes(id('synced')));
  assert.ok(!markdown.includes('탭 안의 문단') && !markdown.includes('작업 실행'));
  const csv = read('.csv');
  assert.ok(csv.includes('자료 정리') && !csv.includes('업무 보드'));
  const hash = (data) => createHash('sha256').update(data).digest('hex');
  assert.equal(hash(read('.txt')), hash(bytes));
});
