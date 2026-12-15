import type { ChartKind, ViewRule, ViewSettings } from './commands';
import type { Property } from './editor';
import type { Metric } from './tableGroups';
import { category } from './tableQuery';

export const chartLabels = {
  bar: ['막대 차트', 'Bar chart'], line: ['선 차트', 'Line chart'],
  donut: ['도넛 차트', 'Donut chart'], number: ['숫자 차트', 'Number chart'],
} satisfies Record<ChartKind, string[]>;

export function isChart(kind: ViewSettings['kind']): kind is ChartKind {
  return Object.hasOwn(chartLabels, kind);
}

export function choices(prop: Property): Metric[] {
  return category(prop) === 'number' ? ['count', 'sum', 'average', 'min', 'max'] : ['count'];
}

export function chooseMetric(rules: ViewRule[], rule: ViewRule, missing: boolean) {
  const match = rules.findIndex(r => r.propertyId === rule.propertyId && r.operator === rule.operator);
  if (match >= 0) return [rule, ...rules.filter((_, i) => i !== match)];
  return [rule, ...rules.slice(missing ? 0 : 1)];
}

// 원본 십진수를 공통 단위 정수로 변환한다. 화면상의 위치와 비율만 소수로 바꾼다.
export function chartScale(values: string[]) {
  const scale = values.reduce((n, v) => Math.max(n, v.split('.')[1]?.length ?? 0), 0);
  const units = values.map(value => {
    if (value === '—') return undefined;
    const [whole, tail = ''] = value.split('.');
    return BigInt(whole + tail.padEnd(scale, '0'));
  });
  let min = 0n, max = 0n, sum = 0n;
  for (const n of units) {
    if (n === undefined) continue;
    if (n < min) min = n;
    if (n > max) max = n;
    sum += n;
  }
  const ratio = (n: bigint, total: bigint) => Number(n * 1000000n / total) / 1000000;
  const y = (n: bigint) => max === min ? .5 : ratio(max - n, max - min);
  const reason = min < 0n ? 'negative' : !sum ? 'zero' : undefined;
  let used = 0n;
  const points = units.map(n => {
    if (n === undefined) return undefined;
    const start = reason ? 0 : ratio(used, sum);
    used += n;
    const share = reason ? 0 : ratio(used, sum) - start;
    const tenths = reason ? 0n : (n * 1000n + sum / 2n) / sum;
    const percentage = !tenths && n > 0n ? '<0.1%' : (Number(tenths) / 10).toFixed(1) + '%';
    return { y: y(n), start, share, percentage };
  });
  return { zero: y(0n), reason, points };
}
