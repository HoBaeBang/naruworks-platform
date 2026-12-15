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
