import { expect, test } from '@playwright/test';
import { dashboardSettings, newDashboard, panels, type Panel } from '../../src/docs/dashboard';

const sum = { propertyId: 'n', operator: 'sum', value: '' };
const avg = { ...sum, operator: 'average' };
const count = { propertyId: 'title', operator: 'count', value: '' };
const same: Panel[] = [{ kind: 'line', metric: sum }, { kind: 'bar', metric: sum }, { kind: 'number', metric: avg }];

test('같은 지표는 한 번만 집계하고 위젯 이동·변경·삭제 후에도 참조를 유지한다', () => {
  const first = dashboardSettings(same);
  expect(first.aggregates).toEqual([sum, avg]);
  expect(first.widgets.map(w => w.aggregate)).toEqual([0, 0, 1]);
  const moved = [same[2], same[1], { ...same[0], metric: count }];
  const next = dashboardSettings(moved);
  expect(next.aggregates).toEqual([avg, sum, count]);
  expect(panels(next.widgets, next.aggregates)).toEqual(moved);
  expect(dashboardSettings(moved.slice(1)).aggregates).toEqual([sum, count]);
});

test('참조가 사라진 위젯은 다음 지표를 표시하지 않고 재선택 전까지 빈 상태를 보존한다', () => {
  const items = panels([{ kind: 'line' }, { kind: 'bar', aggregate: 0 }, { kind: 'number' }], [count]);
  expect(items.map(p => p.metric)).toEqual([undefined, count, undefined]);
  const next = dashboardSettings(items.reverse());
  expect(next.widgets).toEqual([{ kind: 'number' }, { kind: 'bar', aggregate: 0 }, { kind: 'line' }]);
  expect(next.aggregates).toEqual([count]);
});

test('단일 차트에서 대시보드 전환 시 지표를 유지하고 삭제한 지표를 임의 지정하지 않는다', () => {
  expect(newDashboard([avg], 'line', false).widgets).toEqual([
    { kind: 'line', aggregate: 0 }, { kind: 'number', aggregate: 0 },
  ]);
  expect(newDashboard([avg], 'line', true).widgets).toEqual([{ kind: 'line' }, { kind: 'number', aggregate: 0 }]);
});
