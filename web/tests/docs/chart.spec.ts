import { expect, test } from '@playwright/test';
import { chartScale, chooseMetric } from '../../src/docs/chart';

test('긴 십진수 집계에서 부호·누락·0과 좌표 구분', () => {
  const tiny = '0.' + '0'.repeat(98);
  const { zero, points, reason } = chartScale(['-' + tiny + '1', '—', '0', tiny + '3']);
  expect(zero).toBe(.75);
  expect(reason).toBe('negative');
  expect(points.map(p => p?.y)).toEqual([1, undefined, .75, 0]);
  const big = '1' + '0'.repeat(120);
  expect(chartScale([big, big + '0', '0']).points.map(p => p?.y)).toEqual([.9, 0, 1]);
  expect(chartScale(['-1','-9']).zero).toBe(0);
});

test('도넛에서 양수의 비중만 더해 원을 닫고 음수·0 합계·빈 값 처리', () => {
  expect(chartScale(['0', '—']).reason).toBe('zero');
  expect(chartScale(['—']).points).toEqual([undefined]);
  expect(chartScale(['0']).points[0]?.y).toBe(chartScale(['0']).zero);
  expect(chartScale(['-1','7']).reason).toBe('negative');
  const { points } = chartScale(['1', '0', '—', '1', '1']);
  expect(chartScale(['1', '1999']).points[0]?.percentage).toBe('0.1%');
  expect(chartScale(['1', '2000']).points[0]?.percentage).toBe('<0.1%');
  expect(points[1]?.share).toBe(0);
  expect(points[2]).toBeUndefined();
  expect(points.reduce((s,p) => s + (p?.share ?? 0), 0)).toBe(1);
});

test('집계 순서 변경 시 중복을 만들지 않고 삭제 후 재선택은 나머지 지표 보존', () => {
  const count = { propertyId: 'title', operator: 'count', value: '' };
  const sum = { propertyId: 'cost', operator: 'sum', value: '' };
  const avg = { ...sum, operator: 'average' };
  expect(chooseMetric([count, sum], sum, false)).toEqual([sum, count]);
  expect(chooseMetric([sum, count], avg, false)).toEqual([avg, count]);
  expect(chooseMetric([count], sum, true)).toEqual([sum, count]);
});
