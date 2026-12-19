// web에서 node --test tests/docs/litpage-compat.mjs 로 실행한다.
// source.mjs는 합성 입력, export.json은 편집자의 실제 exportTree 결과를 경로와 UTF-8 본문으로
// 담은 시험용 포장이다. 이 JSON 자체는 Litpage의 백업이나 나루닥스의 가져오기 형식이 아니다.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import compiler from 'typescript';
import { hooks } from './litpage-compat/local.mjs';
import * as source from './litpage-compat/source.mjs';
import snapshot from './litpage-compat/export.json' with { type: 'json' };

test('Litpage 원본 → 실제 내보내기 → 나루닥스 파일 가져오기', async (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'naru-litpage-'));
  process.env.NC_DATA_DIR = dir;
  process.env.NC_DB = ':memory:';
  const { db, getRecord, putRecord } = await import('../../../services/litpage/apps/server/src/db.ts');
  t.after(() => {
    db.close();
    rmSync(dir, { recursive: true, force: true });
  });
  const { exportTree } = await import('../../../services/litpage/apps/server/src/content/render.ts');
  const { blockRole } = await import('../../../services/litpage/apps/server/src/records.ts');
  hooks.deregister();
  source.seed(putRecord);

  // 브라우저용 입력 파서의 타입 구문만 제거한다. 열 매핑이나 저장 API를 흉내 내지 않는다.
  const ts = readFileSync(new URL('../../src/docs/importData.ts', import.meta.url), 'utf8');
  const { outputText: js } = compiler.transpileModule(ts, {
    compilerOptions: { module: compiler.ModuleKind.ESNext, target: compiler.ScriptTarget.ES2022 },
  });
  const { readImport } = await import('data:text/javascript;base64,' + Buffer.from(js).toString('base64'));
  function render(userId, options = {}) {
    return exportTree(source.root, {
      format: 'markdown', databaseView: 'default', includeFiles: true, includeSubpages: true,
      userId, canRead: (key) => blockRole(key, userId) !== 'none',
      readUpload: (url) => url === source.upload ? { name: 'note.txt', data: source.bytes } : null,
      ...options,
    });
  }
  function file(result, suffix) {
    const matches = result.files.filter(({ path }) => path.endsWith(suffix));
    assert.equal(matches.length, 1, suffix);
    return matches[0];
  }
  const parse = ({ path, data }) => readImport(new File([data], path.split('/').pop()));
  const exported = render(source.editor);
  const markdown = file(exported, '.md');
  const csv = file(exported, '.csv');
  const children = exported.root.content.map((key) => getRecord('block', key));

  await t.test('경로와 바이트가 고정 표본과 같고 본문에서 실제 CSV를 참조한다', () => {
    assert.deepEqual(
      exported.files.map(({ path, data }) => ({ path, data: Buffer.from(data) })),
      snapshot.map(({ path, data }) => ({ path, data: Buffer.from(data) })),
    );
    for (const [key, entry] of [[source.root, markdown], [source.database, csv]]) {
      assert.ok(entry.path.split('/').pop().includes(key.replaceAll('-', '')));
    }
    assert.ok(decodeURIComponent(markdown.data).includes('](' + csv.path + ')'));
    assert.equal(exported.rootPath, markdown.path);
  });

  await t.test('굵은 글씨·체크는 기호로, 미지원 블록은 제목만 남고 버튼과 누락된 자식은 사라진다', async () => {
    assert.deepEqual(exported.root.content.filter((_, i) => !children[i]), [source.missingChild]);
    assert.ok(children.some((b) => b?.format?.button_automation));
    assert.equal(children.find((b) => b?.type === 'fixture_unknown').format.raw, '추가 정보');
    assert.match(markdown.data, /\*\*봄\*\* 계획\n\n- \[x\] 파종\n\n미지원 제목/);
    assert.doesNotMatch(markdown.data, /물 주기 실행|fixture_unknown|추가 정보/);
    assert.ok(!markdown.data.includes(source.missingChild));
    assert.deepEqual(await parse(markdown), {
      action: 'paste', start: 0, end: 0, text: markdown.data, marks: [],
    });
  });

  await t.test('미확정 제안은 평문처럼 남고 기존 AI 결과 문단은 Markdown에서 빠진다', () => {
    const ai = children.find((b) => b?.type === 'ai_block');
    assert.deepEqual(getRecord('block', ai.content[0]).properties.title, [['기존 결과 문단']]);
    const proposed = children.find((b) => b?.discussions?.length);
    const thread = getRecord('discussion', proposed.discussions[0]);
    assert.equal(thread.type, 'suggestion');
    assert.equal(thread.resolved, false);
    assert.ok(!markdown.data.includes(thread.id));
    assert.match(markdown.data, /주말 점검/);
    assert.doesNotMatch(markdown.data, /기존 결과 문단|일정 정리/);
  });

  await t.test('숫자·관계는 문자열이며 동명 행의 연결과 보드 설정은 일반 표로 복원되지 않는다', async () => {
    const original = getRecord('block', source.row);
    assert.deepEqual(original.properties.link, [['‣', [['p', source.target]]]]);
    assert.equal(getRecord('collection_view', source.board).type, 'board');
    assert.doesNotMatch(csv.data, /작업 보드|일괄 실행/);
    assert.deepEqual(await parse(csv), {
      action: 'setTable',
      cells: [
        ['작업', '수량', '선행', '비고', '편집자 전용'],
        ['준비', '12', '준비', '씨앗, "봄"', '가상 단가'],
        ['준비', '7', '', '', ''],
      ],
    });
    const current = render(source.editor, { databaseView: 'current' });
    assert.deepEqual((await parse(file(current, '.csv'))).cells, [
      ['작업', '수량'], ['준비', '12'], ['준비', '7'],
    ]);
  });

  await t.test('읽기 권한과 열 제한은 내보낼 때 적용되지만 파일에는 권한 정보가 없다', async () => {
    assert.equal(blockRole(source.root, source.reader), 'reader');
    assert.equal(render(source.outsider), null);
    const limited = render(source.reader);
    assert.deepEqual((await parse(file(limited, '.csv'))).cells, [
      ['작업', '수량', '선행', '비고'],
      ['준비', '12', '준비', '씨앗, "봄"'],
      ['준비', '7', '', ''],
    ]);
    assert.doesNotMatch(JSON.stringify(limited.files), /편집자 전용|가상 단가/);
    const html = render(source.reader, { format: 'html', includeComments: true });
    assert.doesNotMatch(JSON.stringify(html.files), /편집자 전용|가상 단가/);
    for (const key of [source.editor, source.reader, 'permissions']) {
      assert.ok(!JSON.stringify(exported.files).includes(key));
    }
  });

  await t.test('HTML은 아이콘·커버 경로와 선택한 댓글을 표시하지만 파일 가져오기는 거부한다', async () => {
    assert.deepEqual(exported.root.format, source.style);
    assert.doesNotMatch(markdown.data, /🌱|cover\.png|확인했습니다/);
    const html = render(source.editor, { format: 'html', includeComments: true });
    const page = file(html, html.rootPath);
    assert.match(page.data, /class="page-icon">🌱/);
    assert.ok(page.data.includes('src="' + source.style.page_cover + '"'));
    assert.ok(!html.files.some(({ path }) => path.endsWith('cover.png')));
    assert.match(page.data, /가상 편집자.*확인했습니다.*discussion-resolved/);
    assert.doesNotMatch(page.data, /👍/);
    const plain = render(source.editor, { format: 'html', includeComments: false });
    assert.doesNotMatch(file(plain, plain.rootPath).data, /확인했습니다/);
    await assert.rejects(parse(page), /파일만 지원/);
    // 글꼴과 전체 폭이 달라도 같은 HTML이 나오는지 실제 레코드를 바꿔 비교한다.
    try {
      putRecord('block', {
        ...exported.root, format: { ...source.style, page_font: 'default', page_full_width: false },
      });
      const changed = render(source.editor, { format: 'html', includeComments: true });
      assert.equal(file(changed, changed.rootPath).data, page.data);
    } finally {
      putRecord('block', exported.root);
    }
  });

  await t.test('첨부 원본 해시와 링크만 남은 누락을 구분하며 TXT는 본문으로만 읽는다', async () => {
    const sha = (data) => createHash('sha256').update(data).digest('hex');
    // 시험용 대조이며 손상 예시는 내보낸 파일에서 첫 바이트를 잘라 가공한다.
    function compare(data) {
      if (!data) return '누락';
      return sha(data) === sha(source.bytes) ? '일치' : '손상';
    }
    const note = file(exported, '/note.txt');
    assert.equal(compare(note.data), '일치');
    const damaged = Buffer.from(note.data).subarray(1);
    assert.equal(compare(damaged), '손상');
    assert.ok(decodeURIComponent(markdown.data).includes('](' + note.path + ')'));
    assert.ok(markdown.data.includes('](' + source.missingUpload + ')'));
    assert.ok(!exported.files.some(({ path }) => path.endsWith('/lost.txt')));
    assert.deepEqual(await parse(note), {
      action: 'paste', start: 0, end: 0, text: source.bytes.toString(), marks: [],
    });
    const noFiles = render(source.editor, { includeFiles: false });
    assert.equal(compare(noFiles.files.find(({ path }) => path === note.path)?.data), '누락');
    assert.ok(file(noFiles, '.md').data.includes(source.upload));
  });

  await t.test('여러 줄 셀을 실제로 내보내도 나루닥스 일반 표는 부분 변환 없이 거부한다', async () => {
    const original = getRecord('block', source.row);
    try {
      putRecord('block', {
        ...original, properties: { ...original.properties, memo: [['첫 줄\n둘째 줄']] },
      });
      const multiline = file(render(source.editor), '.csv');
      assert.match(multiline.data, /"첫 줄\r?\n둘째 줄"/);
      await assert.rejects(parse(multiline), /줄바꿈/);
    } finally {
      putRecord('block', original);
    }
  });
});
