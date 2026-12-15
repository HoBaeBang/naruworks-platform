import { useTranslation } from 'react-i18next';
import { X } from 'lucide-react';
import type { Property } from './editor';
import type { ViewRule } from './commands';
import { category } from './tableQuery';
import { metrics, tones, type Summary, type Highlight, type Metric } from './tableGroups';

export function TableSummary({ summary, columns, total }: { summary: Summary; columns: number; total?: boolean }) {
  return <tr className={total ? 'db-total' : 'db-group'}>
    <th colSpan={columns} scope={total ? 'row' : 'rowgroup'}><SummaryContent summary={summary} /></th>
  </tr>;
}

export function SummaryContent({ summary }: { summary: Summary }) {
  const en = useTranslation().i18n.language === 'en';
  return <div className="db-summary">
        <strong>{summary.name} · {summary.size}{en ? (summary.size === 1 ? ' row' : ' rows') : '행'}</strong>
        {summary.values.map(({ name, metric, value, errors, empty }, i) =>
          <span key={i}>
            {name} {metrics[metric][en ? 1 : 0]} <b>{value}</b>
            {empty > 0 && <small> · {en ? 'Empty' : '빈 값'} {empty}</small>}
            {errors > 0 && <small> · {en ? 'Errors' : '오류'} {errors}</small>}
          </span>)}
      </div>;
}

export function ColorMark({ highlight }: { highlight: Highlight }) {
  const en = useTranslation().i18n.language === 'en';
  return <span className="db-color-mark">
    {en ? 'Rule ' : '규칙 '}{highlight.priority} · {tones[highlight.color][en ? 1 : 0]}
  </span>;
}

function choices(prop: Property): Metric[] {
  return category(prop) === 'number' ? ['count', 'sum', 'average', 'min', 'max'] : ['count'];
}

export function GroupSettings({ board, fields, groupBy, aggregates, setGroup, edit }: {
  board: boolean; fields: Property[]; groupBy?: string; aggregates: ViewRule[];
  setGroup: (id?: string) => void; edit: (i: number, rule?: ViewRule) => void;
}) {
  const en = useTranslation().i18n.language === 'en';
  const free = (id: string, op: Metric, index: number) =>
    !aggregates.some((rule, i) => index !== i && rule.propertyId === id && rule.operator === op);
  const next = (p: Property, index: number) => choices(p).find(op => free(p.id, op, index));
  const suggested = fields.find(p => category(p) === 'number' && next(p, -1)) ?? fields.find(p => next(p, -1));
  const add = () => {
    if (!suggested) return;
    const op = category(suggested) === 'number' && free(suggested.id, 'sum', -1) ? 'sum' : next(suggested, -1)!;
    edit(aggregates.length, { operator: op, propertyId: suggested.id, value: '' });
  };
  return <>
    <div className="db-rule">
      {!board && <label className="db-group-picker">{en ? 'Group by' : '그룹 기준'}
        <select aria-label={en ? 'Group by' : '그룹 기준'} value={groupBy ?? ''} onChange={e => setGroup(e.target.value || undefined)}>
          <option value="">{en ? 'No grouping' : '그룹 없음'}</option>
          {fields.map(p => <option key={p.id} value={p.id}>{p.name}</option>)}
        </select>
      </label>}
      <button className="drive-btn" disabled={!suggested || aggregates.length >= 8} onClick={add}>
        {en ? 'Add calculation' : '집계 추가'}</button>
    </div>
    {aggregates.map((rule, i) => {
      const prop = fields.find(f => f.id === rule.propertyId)!;
      const title = (en ? 'Calculation ' : '집계 ') + (i + 1);
      return <div key={i} className="db-rule">
        <select aria-label={title + (en ? ' property' : ' 속성')} value={rule.propertyId} onChange={e => {
          const field = fields.find(p => p.id === e.target.value)!;
          edit(i, { ...rule, propertyId: field.id, operator: next(field, i)! });
        }}>
          {fields.map(p => <option key={p.id} value={p.id} disabled={!next(p, i)}>{p.name}</option>)}
        </select>
        <select aria-label={title + (en ? ' operation' : ' 방식')} value={rule.operator}
          onChange={e => edit(i, { ...rule, operator: e.target.value })}>
          {choices(prop).map(op => <option key={op} value={op} disabled={!free(prop.id, op, i)}>
            {metrics[op][en ? 1 : 0]}</option>)}
        </select>
        <button aria-label={title + (en ? ' remove' : ' 제거')} onClick={() => edit(i)}>
          <X size={16} aria-hidden />
        </button>
      </div>;
    })}
    {aggregates.length > 0 && <small>{en
      ? 'Calculations skip empty cells and errors. Counts include zero and unchecked values.'
      : '빈 값과 오류는 집계에서 뺍니다. 0과 체크 해제는 개수에 포함합니다.'}</small>}
  </>;
}
