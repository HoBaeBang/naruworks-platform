// 직접 만든 Litpage 레코드 입력이다. 실제 회원이나 서비스 백업에서 추출한 자료가 아니다.
// 고정 식별자로 같은 제목의 두 행, 사라진 자식과 첨부를 이름 대신 참조로 대조한다.
const id = (n) => '00000000-0000-4000-8000-' + String(n).padStart(12, '0');
export const editor = id(1), reader = id(2), outsider = id(3);
const space = id(4);
export const root = id(5), database = id(6), collection = id(7), board = id(8);
export const row = id(9), target = id(10), missingChild = id(11);
export const upload = '/files/' + id(12) + '/note.txt';
export const missingUpload = '/files/' + id(13) + '/lost.txt';
export const bytes = Buffer.from('첨부 원문\n');
export const style = {
  page_icon: '🌱',
  page_cover: '/files/' + id(14) + '/cover.png',
  page_cover_position: 0.4,
  page_font: 'mono',
  page_full_width: true,
};

export function seed(put) {
  function record(table, key, fields) {
    put(table, {
      id: key, version: 1, alive: true, space_id: space,
      created_time: 1000, last_edited_time: 1000, created_by_id: editor, last_edited_by_id: editor,
      parent_id: root, parent_table: 'block', ...fields,
    });
  }
  put('lit_user', { id: editor, version: 1, name: '가상 편집자' });
  record('block', root, {
    type: 'page', parent_id: space, parent_table: 'space',
    properties: { title: [['텃밭 기록']] }, format: style,
    permissions: [
      { type: 'user_permission', user_id: editor, role: 'editor' },
      { type: 'user_permission', user_id: reader, role: 'reader' },
    ],
    content: [id(20), id(21), id(22), id(23), id(24), id(25), id(26), id(28), missingChild, database],
    discussions: [id(30)],
  });
  record('block', id(20), { type: 'text', properties: { title: [['봄', [['b']]], [' 계획']] } });
  record('block', id(21), { type: 'to_do', properties: { title: [['파종']], checked: [['Yes']] } });
  record('block', id(22), {
    type: 'button', properties: { title: [['물 주기 실행']] },
    format: { button_automation: { actions: [] } },
  });
  // 알 수 없는 형식에 대한 가공 예시다. Litpage의 정식 블록 종류가 아니다.
  record('block', id(23), {
    type: 'fixture_unknown', properties: { title: [['미지원 제목']] }, format: { raw: '추가 정보' },
  });
  record('block', id(24), { type: 'file', properties: { source: [[upload]] } });
  record('block', id(25), { type: 'file', properties: { source: [[missingUpload]] } });
  // 기존 AI 결과는 자식 문단으로만 작성한다. 생성이나 실행은 하지 않는다.
  record('block', id(26), {
    type: 'ai_block', format: { ai_prompt: '일정 정리', ai_output: 'custom' }, content: [id(27)],
  });
  record('block', id(27), {
    type: 'text', parent_id: id(26), properties: { title: [['기존 결과 문단']] },
  });
  record('block', id(28), {
    type: 'text', properties: { title: [['주말 점검', [['si', id(32)]]]] }, discussions: [id(32)],
  });
  record('discussion', id(32), {
    type: 'suggestion', parent_id: id(28), resolved: false, comments: [id(33)],
  });
  record('comment', id(33), {
    parent_table: 'discussion', parent_id: id(32), text: [], suggestion: true,
  });
  record('discussion', id(30), {
    type: 'page', resolved: true, context: [['봄 계획']], comments: [id(31)],
  });
  record('comment', id(31), {
    parent_table: 'discussion', parent_id: id(30), text: [['확인했습니다']], reactions: { '👍': [reader] },
  });
  record('block', database, { type: 'collection_view', collection_id: collection, view_ids: [board] });
  record('collection', collection, {
    parent_id: database, name: [['작업 목록']],
    schema: {
      title: { type: 'title', name: '작업' },
      cost: { type: 'number', name: '수량' },
      link: { type: 'relation', name: '선행', collection_id: collection },
      memo: { type: 'text', name: '비고' },
      private: {
        type: 'text', name: '편집자 전용',
        property_permissions: { default_access: 'none', overrides: [] },
      },
      run: { type: 'button', name: '일괄 실행' },
    },
  });
  record('collection_view', board, {
    parent_id: database, type: 'board', name: '작업 보드', page_sort: [row, target],
    format: { board_properties: [{ property: 'cost', visible: true }, { property: 'link', visible: false }] },
  });
  const page = { type: 'page', parent_table: 'collection', parent_id: collection };
  record('block', row, {
    ...page, properties: {
      title: [['준비']], cost: [['12']], link: [['‣', [['p', target]]]],
      memo: [['씨앗, "봄"']], private: [['가상 단가']],
    },
  });
  record('block', target, { ...page, properties: { title: [['준비']], cost: [['7']] } });
}
