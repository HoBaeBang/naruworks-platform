import { ChartColumn, ChartLine, ChartPie, Hash } from 'lucide-react';
import { useId, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { ChartView } from './ChartView';
import { chartLabels, choices } from './chart';
import type { ChartKind, ViewSettings, ViewRule } from './commands';
import type { Page, Property } from './editor';
import { groupRows, metrics } from './tableGroups';
import { category, queryRows } from './tableQuery';
import './chartCreator.css';

export type ChartDraft = ViewSettings & { kind: ChartKind; aggregates: [ViewRule] };

export function newChart(settings: ViewSettings, fields: Property[]): ChartDraft {
  const numeric =
    fields.find((p) => p.kind === 'number') ??
    fields.find((p) => category(p) === 'number' && p.kind !== 'autoNumber');
  const group =
    fields.find((p) => p.kind === 'status') ?? fields.find((p) => p.kind === 'select') ?? fields[0];
  const { filters, sorts, matchAny, search, colors } = settings;
  return {
    name: '',
    kind: 'bar',
    filters,
    sorts,
    matchAny,
    search,
    colors,
    groupBy: settings.groupBy ?? group.id,
    aggregates: [
      { propertyId: (numeric ?? fields[0]).id, operator: numeric ? 'sum' : 'count', value: '' },
    ],
  };
}

export function chartName(kind: ChartKind, en: boolean, existing: Set<string>) {
  const base = chartLabels[kind][en ? 1 : 0];
  let name = base;
  for (let number = 2; existing.has(name.toLowerCase()); number++) name = base + ' ' + number;
  return name;
}

const kinds = [
  ['bar', ChartColumn, '항목별 비교', 'Compare groups'],
  ['line', ChartLine, '변화 추이', 'Show trends'],
  ['donut', ChartPie, '전체 중 비중', 'Show shares'],
  ['number', Hash, '전체 요약', 'Show a total'],
] as const;

type Props = {
  draft: ChartDraft;
  update: (value: ChartDraft) => void;
  fields: Property[];
  source: Page;
  pages: Page[];
  rows: Page[];
  busy: boolean;
  children: ReactNode;
};

export function ChartCreator({
  draft,
  update,
  fields,
  source,
  pages,
  rows,
  busy,
  children,
}: Props) {
  const id = useId();
  const en = useTranslation().i18n.language === 'en';
  const lang = en ? 'en' : 'ko';
  const metric = draft.aggregates[0];
  const value = fields.find((p) => p.id === metric.propertyId)!;
  const group = fields.find((p) => p.id === draft.groupBy);
  const visible = queryRows(rows, source, pages, fields, draft, lang);
  const result = groupRows(visible, source, pages, fields, draft, lang);
  const setMetric = (propertyId: string, operator: string) =>
    update({ ...draft, aggregates: [{ propertyId, operator, value: '' }] });
  return (
    <>
      <fieldset className="chart-types" disabled={busy}>
        <legend className="sr-only">{en ? 'Chart type' : '차트 유형'}</legend>
        {kinds.map(([kind, Icon, ko, english]) => (
          <label key={kind}>
            <input
              name={id}
              type="radio"
              value={kind}
              checked={draft.kind === kind}
              aria-label={chartLabels[kind][en ? 1 : 0]}
              onChange={() => update({ ...draft, kind })}
            />
            <Icon aria-hidden size={22} />
            <b>{chartLabels[kind][en ? 1 : 0]}</b>
            <span>{en ? english : ko}</span>
          </label>
        ))}
      </fieldset>
      <div className="chart-workspace">
        <div className="chart-fields">
          <label>
            {en ? 'Group by' : '그룹 기준'}
            <select
              value={draft.groupBy ?? ''}
              disabled={busy}
              onChange={(e) => update({ ...draft, groupBy: e.target.value || undefined })}
            >
              <option value="">{en ? 'No grouping' : '그룹 없음'}</option>
              {fields.map((p) => (
                <option value={p.id} key={p.id}>
                  {p.name}
                </option>
              ))}
            </select>
          </label>
          <label>
            {en ? 'Value' : '표시할 값'}
            <select
              value={value.id}
              disabled={busy}
              onChange={(e) => {
                const next = fields.find((p) => p.id === e.target.value)!;
                setMetric(next.id, category(next) === 'number' ? 'sum' : 'count');
              }}
            >
              {fields.map((p, i) => (
                <option value={p.id} key={p.id}>
                  {i ? p.name : en ? 'Row count' : '행 수'}
                </option>
              ))}
            </select>
          </label>
          <label>
            {en ? 'Calculate' : '계산 방법'}
            <select
              value={metric.operator}
              disabled={busy || choices(value).length === 1}
              onChange={(e) => setMetric(value.id, e.target.value)}
            >
              {choices(value).map((op) => (
                <option value={op} key={op}>
                  {metrics[op][en ? 1 : 0]}
                </option>
              ))}
            </select>
          </label>
          {value.id === source.titlePropertyId && (
            <small>
              {en ? 'Each row contributes one title.' : '행 수는 제목이 있는 행의 개수입니다.'}
            </small>
          )}
          {children}
        </div>
        <section className="chart-preview" aria-label={en ? 'Preview' : '미리보기'}>
          <h3>
            {en ? 'Preview' : '미리보기'}
            <small aria-live="polite">
              {en
                ? visible.length + ' of ' + rows.length + ' rows'
                : '전체 ' + rows.length + '행 중 ' + visible.length + '행'}
            </small>
          </h3>
          <ChartView kind={draft.kind} result={result} group={group} />
          {!rows.length && (
            <small>
              {en
                ? 'Add rows to the table to see data here.'
                : '표에 행을 추가하면 차트에 값이 나타납니다.'}
            </small>
          )}
        </section>
      </div>
    </>
  );
}
