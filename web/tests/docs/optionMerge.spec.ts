import { test, expect } from '@playwright/test';
import { mergeDefinition } from '../../src/docs/optionMerge';

const first = { id: 'a', name: '접수', stage: 'todo' as const };
const second = { id: 'b', name: '검토', stage: 'inProgress' as const };
const third = { id: 'c', name: '승인', stage: 'done' as const };
const base = { name: '상태', options: [first, second, third] };

test('선택지 개명은 다른 기기에서 바꾼 단계와 속성 이름, 순서, 신규 항목을 유지한다', () => {
  const mine = { ...base, options: [first, { ...second, name: '검토 대기' }, third] };
  const theirs = {
    name: '검수 단계',
    options: [{ ...second, stage: 'todo' as const }, first, { ...second, id: 'd' }, third],
  };
  const result = mergeDefinition(base, mine, theirs, true);
  expect(result.conflict).toBe(false);
  expect(result.name).toBe('검수 단계');
  expect(result.options.map((o) => o.id)).toEqual(['b', 'a', 'd', 'c']);
  expect(result.options[0]).toEqual({ id: 'b', name: '검토 대기', stage: 'todo' });
});

test('양쪽 모두 순서와 이름을 다르게 변경하면 명시적으로 선택한 쪽을 반영한다', () => {
  const mine = { name: '단계', options: [second, first, third] };
  const theirs = { name: '절차', options: [third, second, first] };
  expect(mergeDefinition(base, mine, theirs, true)).toEqual({ ...mine, conflict: true });
  expect(mergeDefinition(base, mine, theirs, false)).toEqual({ ...theirs, conflict: true });
});

test('삭제와 개명이 경합하면 삭제된 ID를 재사용하지 않는다', () => {
  const mine = { ...base, options: [first, { ...second, name: '심사' }, third] };
  const theirs = { ...base, options: [first, third] };
  const keep = mergeDefinition(base, mine, theirs, true);
  expect(keep.conflict).toBe(true);
  expect(keep.options[1]).toEqual({ name: '심사', stage: 'inProgress' });
  expect(mergeDefinition(base, mine, theirs, false).options).toEqual(theirs.options);
  expect(mergeDefinition(base, theirs, mine, true).options).toEqual(theirs.options);
});
