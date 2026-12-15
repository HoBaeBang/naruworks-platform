import { isChart } from './chart';
import { stageNames, type RuleColor, type ViewSettings } from './commands';
import type { Page, Property } from './editor';
import { category, cell, localDay, matchesRule } from './tableQuery';

export const metrics = {
  count: ['개수', 'Count'], sum: ['합계', 'Sum'], average: ['평균', 'Average'],
  min: ['최소', 'Minimum'], max: ['최대', 'Maximum'],
} as const;
export type Metric = keyof typeof metrics;
export const tones = {
  blue: ['파랑', 'Blue'], green: ['초록', 'Green'], amber: ['주황', 'Amber'],
  red: ['빨강', 'Red'], purple: ['보라', 'Purple'],
} as const;
type Lang = 'ko' | 'en';
export type Highlight = { color: RuleColor; priority: number };
export type Summary = {
  name: string; size: number;
  values: { name: string; metric: Metric; value: string; errors: number; empty: number }[];
};

function format(units: bigint, scale: number) {
  const sign = units < 0n ? '-' : '';
  const digits = (units < 0n ? -units : units).toString().padStart(scale + 1, '0');
  if (!scale) return sign + digits;
  const fraction = digits.slice(-scale).replace(/0+$/, '');
  return sign + digits.slice(0, -scale) + (fraction ? '.' + fraction : '');
}

// 합계는 가장 긴 소수부에 맞춘 정수로 구한다. 평균은 적어도 소수 12자리까지 계산하며
// 입력 소수부가 더 길면 그 길이를 유지한다. 중간값은 0에서 먼 쪽으로 반올림한다.
export function numericMetric(values: string[], op: Metric) {
  if (op === 'count') return String(values.length);
  if (!values.length) return '—';
  const scale = values.reduce((n, v) => Math.max(n, v.split('.')[1]?.length ?? 0), op === 'average' ? 12 : 0);
  const numbers = values.map(v => {
    const [whole, tail = ''] = v.split('.');
    return BigInt(whole + tail.padEnd(scale, '0'));
  });
  let result = numbers.reduce((a, b) => op === 'min' ? (a < b ? a : b) : op === 'max' ? (a > b ? a : b) : a + b);
  if (op === 'average') {
    const divisor = BigInt(numbers.length);
    result = (result + (result < 0n ? -1n : 1n) * (divisor / 2n)) / divisor;
  }
  return format(result, scale);
}

// 입력은 권한을 적용한 뒤 검색·필터·정렬까지 마친 행만 받는다. 집계 결과나 색은 저장하지 않는다.
export function groupRows(rows: Page[], source: Page, pages: Page[], fields: Property[], settings: ViewSettings, lang: Lang) {
  const highlights = new Map<string, Highlight>();
  if (!settings.groupBy && !settings.aggregates?.length && !settings.colors?.length)
    return { groups: [{ key: 'rows', rows, summary: undefined }], overall: undefined, highlights };
  const byId = new Map(fields.map(p => [p.id, p]));
  const related = new Map(pages.filter(p => p.rowId).map(p => [p.rowId!, p]));
  const group = settings.groupBy ? byId.get(settings.groupBy) : undefined;
  const { aggregates = [], colors = [] } = settings;
  const read = (row: Page, p: Property) => cell(row, p, source, related, lang);
  const buckets = new Map<string, { key: string; name: string; rows: Page[] }>();
  const add = (key: string, name: string, row?: Page) => {
    if (!buckets.has(key)) buckets.set(key, { key, name, rows: [] });
    if (row) buckets.get(key)!.rows.push(row);
  };
  const numericError = (row: Page, p: Property, text: string) =>
    category(p) === 'number' && !text && row.values?.[p.id] !== undefined;

  // 보드에서는 검색 결과에 따라 열 순서나 드롭 대상이 바뀌지 않는다.
  const board = settings.kind === 'board';
  if (board && group) {
    for (const o of group.options ?? [])
      add(o.id, o.stage ? o.name + ' (' + stageNames[lang][o.stage] + ')' : o.name);
    add('empty', lang === 'ko' ? '미지정' : 'Unassigned');
  }

  function summarize(name: string, members: Page[]): Summary {
    const values = aggregates.flatMap(rule => {
      const prop = byId.get(rule.propertyId);
      if (!prop) return [];
      const metric = rule.operator as Metric;
      let errors = 0;
      const items: string[] = [];
      for (const row of members) {
        const text = read(row, prop);
        if (numericError(row, prop, text)) errors++;
        else if (text) items.push(text);
      }
      return [{ name: prop.name, metric, value: numericMetric(items, metric), errors,
        empty: members.length - items.length - errors }];
    });
    return { name, size: members.length, values };
  }

  for (const row of rows) {
    const i = colors.findIndex(rule => matchesRule(rule, row, byId, p => read(row, p)));
    const color = colors[i]?.color;
    if (color) highlights.set(row.id, { color, priority: i + 1 });
    if (!group) continue;
    const text = read(row, group);
    if (numericError(row, group, text)) {
      add('error', lang === 'ko' ? '계산 오류' : 'Calculation error', row);
    } else if (!text) {
      add('empty', lang === 'ko' ? '비어 있음' : 'Empty', row);
    } else if (group.kind === 'select' || group.kind === 'status') {
      const selected = row.values?.[group.id];
      if (Array.isArray(selected)) add(selected[0], text, row);
    } else {
      const name = category(group) === 'number' ? numericMetric([text], 'sum')
        : group.kind === 'createdAt' || group.kind === 'editedAt' ? localDay(text) : text;
      // 이름이 같은 관계 행이나 쉼표를 포함한 선택지도 보이는 ID 조합으로 구분한다.
      const raw = row.values?.[group.id];
      const key = Array.isArray(raw) ? raw.filter(id => group.kind === 'relation'
        ? related.get(id)?.sourceId === group.targetId : group.options?.some(o => o.id === id)).sort().join(',') : name;
      add('value:' + key, name, row);
    }
  }
  if (group?.kind === 'select' || group?.kind === 'status') {
    for (const o of group.options ?? [])
      add(o.id, o.stage ? o.name + ' (' + stageNames[lang][o.stage] + ')' : o.name);
  }
  const groups = group ? [...buckets.values()].map(b => ({
    key: b.key, rows: b.rows, summary: summarize(board || settings.kind === 'dashboard' || isChart(settings.kind) ? b.name : group.name + ' · ' + b.name, b.rows),
  })) : [{ key: 'rows', rows, summary: undefined }];
  const overall = group || aggregates.length ? summarize(lang === 'ko' ? '전체' : 'Total', rows) : undefined;
  return { groups, overall, highlights };
}

export type GroupedRows = ReturnType<typeof groupRows>;
