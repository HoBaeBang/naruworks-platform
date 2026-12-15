import type { ChartKind, ViewRule, ViewWidget } from './commands';

export type Panel = { kind: ChartKind; metric?: ViewRule };

export function panels(widgets: ViewWidget[], aggregates: ViewRule[]): Panel[] {
  return widgets.map(({ kind, aggregate }) => ({ kind, metric: aggregate === undefined ? undefined : aggregates[aggregate] }));
}

// 위젯의 순서와 지표를 함께 변경한다. 같은 지표는 한 번만 집계하고 사용하지 않는 참조는 남기지 않는다.
export function dashboardSettings(items: Panel[]) {
  const aggregates: ViewRule[] = [];
  const widgets = items.map(({ kind, metric }): ViewWidget => {
    if (!metric) return { kind };
    const index = aggregates.findIndex(r => r.propertyId === metric.propertyId && r.operator === metric.operator);
    return { kind, aggregate: index < 0 ? aggregates.push(metric) - 1 : index };
  });
  return { widgets, aggregates };
}

export function newDashboard(aggregates: ViewRule[], kind: ChartKind, missing: boolean) {
  const items: Panel[] = aggregates.map((metric, i) => ({ kind: i === 0 && !missing ? kind : 'number', metric }));
  if (missing && items.length < 8) items.unshift({ kind });
  if (items.length === 1 && !missing) {
    items.push({ kind: kind === 'number' ? 'bar' : 'number', metric: aggregates[0] });
  }
  return dashboardSettings(items);
}
