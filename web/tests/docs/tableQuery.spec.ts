import { groupRows, numericMetric } from '../../src/docs/tableGroups';
import { expect, test } from '@playwright/test';
import type { ViewRule, ViewSettings } from '../../src/docs/commands';
import type { Page, Property } from '../../src/docs/editor';
import { queryRows } from '../../src/docs/tableQuery';

const source: Page = {
  title: '업무', id: 's', parentId: null, sourceId: 'source', state: 'active', position: 0,
  titlePropertyId: 'title',
};
const fields: Property[] = [
  { id: 'title', kind: 'text', name: '제목' },
  { id: 'n', kind: 'number', name: '금액' },
  { id: 'done', kind: 'checkbox', name: '완료' },
  { id: 'date', kind: 'dateRange', name: '기간' },
  { id: 'tag', kind: 'multiSelect', name: '선택', options: [{ id: 'a', name: '접수' }] },
  { id: 'link', kind: 'relation', name: '대상', targetId: 'target' },
  { id: 'total', kind: 'formula', name: '합계' },
  { id: 'file', kind: 'file', name: '첨부' },
];
const row = (title: string, values?: Page['values']): Page =>
  ({ ...source, id: title, title, rowId: title, titlePropertyId: undefined, values, parentId: 's' });
const rows = [
  row('갑', { n: '9007199254740993.001', done: false, date: '2028-02-29/2028-03-02',
    tag: ['a'], link: ['보이는키', '숨긴키'], total: '3.0001', hidden: '접근제한' }),
  row('을', { n: '9007199254740993.0009', done: true, total: '#REF!' }),
  row('병', { n: '-0.000' }), row('정', { n: '-0.00001' }), row('무'), row('기', { n: '0' }),
];
rows[1].files = { file: { name: '설문지.pdf', id: '원본키', size: 22, mime: 'application/pdf', sha256: '지문' } };
const related = { ...row('공연장'), rowId: '보이는키', sourceId: 'target' };
const rule = (propertyId: string, operator: string, value = ''): ViewRule => ({ propertyId, operator, value });
function titles(partial: Partial<ViewSettings>) {
  const settings: ViewSettings = { kind: 'table', name: '', matchAny: false, search: '', filters: [], sorts: [], ...partial };
  return queryRows(rows, source, [...rows, related], fields, settings, 'ko').map(r => r.title);
}

test('부호·음의 영·고정밀 소수와 빈 값을 구분하고 같은 값은 원본 순서를 유지한다', () => {
  expect(titles({ sorts: [rule('n', 'asc')] })).toEqual(['정', '병', '기', '을', '갑', '무']);
  expect(titles({ sorts: [rule('n', 'desc'), rule('title', 'asc')] })).toEqual(['갑', '을', '기', '병', '정', '무']);
  expect(titles({ filters: [rule('n', 'equals', '0')] })).toEqual(['병', '기']);
  expect(titles({ filters: [rule('total', 'gt', '3')] })).toEqual(['갑']);
  expect(titles({})).toEqual(['갑', '을', '병', '정', '무', '기']);
});

test('선택지 ID와 해제·기간 시작일을 기준으로 AND와 OR을 구분한다', () => {
  const filters = [rule('tag', 'has', 'a'), rule('done', 'unchecked'), rule('date', 'lt', '2028-03-01')];
  expect(titles({ filters })).toEqual(['갑']);
  filters.push(rule('done', 'checked'));
  expect(titles({ filters })).toEqual([]);
  expect(titles({ filters, matchAny: true })).toEqual(['갑', '을']);
  expect(titles({ filters: [rule('done', 'empty')] })).toEqual(['병', '정', '무', '기']);
});

test('공개된 표시값만 검색하며 숨긴 열, 관계 키와 첨부 식별자를 사용하지 않는다', () => {
  for (const search of ['갑', '공연장', '접수', '3.0001', '2028-02-29']) expect(titles({ search })).toEqual(['갑']);
  expect(titles({ search: '설문지.PDF' })).toEqual(['을']);
  for (const search of ['접근제한', '숨긴키', '보이는키', '원본키', '지문']) expect(titles({ search })).toEqual([]);
});

test('그룹 집계는 긴 십진수·음수·평균 반올림을 정수로 처리하고 빈 결과를 0과 구분한다', () => {
  const n = '9'.repeat(128);
  expect(numericMetric([n, '1'], 'sum')).toBe('1' + '0'.repeat(128));
  expect(numericMetric(['9007199254740993.001', '-9007199254740993.0009'], 'sum')).toBe('0.0001');
  expect(numericMetric(['-0.000000000001', '0'], 'average')).toBe('-0.000000000001');
  expect(numericMetric(['0.000000000000001', '0'], 'average')).toBe('0.000000000000001');
  expect(numericMetric(['-2', '0', '0'], 'average')).toBe('-0.666666666667');
  expect(numericMetric(['-2', '-10.5', '3'], 'min')).toBe('-10.5');
  expect(numericMetric(['-2', '-10.5', '3'], 'max')).toBe('3');
  expect(numericMetric([], 'sum')).toBe('—');
  expect(numericMetric([], 'count')).toBe('0');
});

const summarized = (partial: Partial<ViewSettings>, props = fields, data = rows) => {
  const settings: ViewSettings = { kind: 'table', name: '', matchAny: false, search: '', filters: [], sorts: [], ...partial };
  const pages = [...data, related];
  const visible = queryRows(data, source, pages, props, settings, 'ko');
  return groupRows(visible, source, pages, props, settings, 'ko');
};

test('정렬과 필터 이후 그룹·전체에 같은 행을 한 번씩 집계하고 오류와 빈 값을 따로 센다', () => {
  const result = summarized({ groupBy: 'done', filters: [rule('n', 'present')], sorts: [rule('n', 'asc')],
    aggregates: [rule('done', 'count'), rule('total', 'sum'), rule('n', 'min')] });
  expect(result.groups.map(g => g.summary?.name)).toEqual(['완료 · 비어 있음', '완료 · 선택됨', '완료 · 해제됨']);
  expect(result.groups[0].rows.map(r => r.title)).toEqual(['정', '병', '기']);
  expect(result.groups[1].summary?.values[1]).toMatchObject({ value: '—', errors: 1, empty: 0 });
  expect(result.overall?.size).toBe(5);
  expect(result.overall?.values.map(v => v.value)).toEqual(['2', '3.0001', '-0.00001']);
  expect(result.overall?.values[1]).toMatchObject({ errors: 1, empty: 3 });
  expect(summarized({ groupBy: 'n' }).groups.find(g => g.summary?.name === '금액 · 0')?.rows).toHaveLength(2);
  expect(summarized({ groupBy: 'date' }).groups[0].summary?.name).toContain('2028-02-29');
  expect(summarized({ groupBy: 'title' }).groups).toHaveLength(rows.length);
});

test('그룹·색은 보이는 연결과 표시값만 사용하고 위쪽 규칙을 먼저 적용한다', () => {
  const result = summarized({ groupBy: 'link', aggregates: [rule('link', 'count'), rule('hidden', 'count')],
    colors: [
      { ...rule('hidden', 'present'), color: 'red' }, { ...rule('link', 'contains', '숨긴키'), color: 'amber' },
      { ...rule('tag', 'has', 'a'), color: 'green' }, { ...rule('n', 'gt', '0'), color: 'blue' },
    ] });
  expect(result.highlights.get('갑')).toEqual({ color: 'green', priority: 3 });
  expect(result.highlights.get('을')).toEqual({ color: 'blue', priority: 4 });
  expect(result.groups[0].summary?.name).toBe('대상 · 공연장');
  expect(result.overall?.values.map(v => v.value)).toEqual(['1']);
  expect(JSON.stringify(result.groups.map(g => g.summary))).not.toContain('숨긴키');
  const status: Property = { id: 'stage', kind: 'status', name: '단계',
    options: [{ id: 'one', name: '검토', stage: 'todo' }, { id: 'two', name: '승인', stage: 'done' }] };
  const empty = summarized({ groupBy: 'stage', search: '없는 제목', aggregates: [rule('title', 'count')] }, [...fields, status]);
  expect(empty.groups.map(g => g.summary?.size)).toEqual([0, 0]);
  expect(empty.overall?.values[0].value).toBe('0');
});

test('보드 열은 빈 결과에도 정의 순서와 미지정 열을 유지하고 정렬은 열 안에서 적용한다', () => {
  const basis: Property = { id: 'stage', name: '단계', kind: 'select',
    options: [{ id: 'one', name: '검토' }, { id: 'two', name: '승인' }] };
  const data = [row('나', { stage: ['two'], n: '7' }), row('가', { stage: ['two'], n: '2' }), row('다')];
  const settings: Partial<ViewSettings> = { kind: 'board', groupBy: 'stage', sorts: [rule('n', 'asc')],
    aggregates: [rule('n', 'sum')], colors: [{ ...rule('n', 'gt', '3'), color: 'green' }] };
  const result = summarized(settings, [...fields, basis], data);
  expect(result.groups.map(g => g.key)).toEqual(['one', 'two', 'empty']);
  expect(result.groups.map(g => g.rows.map(r => r.rowId))).toEqual([[], ['가', '나'], ['다']]);
  expect(result.groups[1].summary?.values[0].value).toBe('9');
  expect(result.highlights.get('나')?.color).toBe('green');
  const empty = summarized({ ...settings, search: '없음' }, [...fields, basis], data);
  expect(empty.groups.map(g => g.summary?.name)).toEqual(['검토', '승인', '미지정']);
  expect(empty.groups.map(g => g.summary?.size)).toEqual([0, 0, 0]);
  const deleted = summarized(settings, fields, data);
  expect(deleted.groups.map(g => g.key)).toEqual(['rows']);
  for (const kind of ['list', 'gallery', 'board'] as const) {
    for (const search of ['숨긴키', '원본키', '지문', '접근제한'])
      expect(titles({ kind, search })).toEqual([]);
  }
});
