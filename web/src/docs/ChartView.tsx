import { useTranslation } from 'react-i18next';
import { chartLabels, chartScale, choices, chooseMetric } from './chart';
import { metrics, type GroupedRows, type Summary } from './tableGroups';
import type { ChartKind, ViewRule } from './commands';
import type { Property } from './editor';
import './chart.css';

export function MetricSelect({ fields, selected, name, choose, allowed }: {
  fields: Property[]; selected?: ViewRule; name: string; choose: (rule: ViewRule) => void; allowed?: ViewRule[];
}) {
  const en = useTranslation().i18n.language === 'en';
  const options = fields.flatMap(p => choices(p).map(operator => ({
    rule: { propertyId: p.id, operator, value: '' }, label: p.name + ' · ' + metrics[operator][en ? 1 : 0],
  })));
  const index = options.findIndex(({ rule }) =>
    selected?.propertyId === rule.propertyId && selected.operator === rule.operator);
  return <select aria-label={name} value={index < 0 ? '' : index}
    onChange={e => choose(options[Number(e.target.value)].rule)}>
    {index < 0 && <option value="" disabled>{en ? 'Select' : '선택하세요'}</option>}
    {options.map(({ rule, label }, i) => <option key={i} value={i}
      disabled={allowed && !allowed.some(r => r.propertyId === rule.propertyId && r.operator === rule.operator)}>
      {label}</option>)}
  </select>;
}

export function ChartSettings({ fields, aggregates, groupBy, missing, select, setGroup, dashboard }: {
  fields: Property[]; aggregates: ViewRule[]; groupBy?: string; missing: boolean; dashboard: boolean;
  select: (rules: ViewRule[]) => void; setGroup: (id?: string) => void;
}) {
  const en = useTranslation().i18n.language === 'en';
  return <div className="db-board-basis">
    {!dashboard && <label>{en ? 'Chart metric' : '차트 지표'}
      <MetricSelect fields={fields} name={en ? 'Chart metric' : '차트 지표'} selected={missing ? undefined : aggregates[0]}
        allowed={missing && aggregates.length >= 8 ? aggregates : undefined}
        choose={rule => select(chooseMetric(aggregates, rule, missing))} />
    </label>}
    <label>{en ? 'Group by' : '그룹 기준'}
      <select aria-label={en ? 'Group by' : '그룹 기준'} value={groupBy ?? ''} onChange={e => setGroup(e.target.value || undefined)}>
        <option value="">{en ? 'No grouping' : '그룹 없음'}</option>
        {fields.map(p => <option key={p.id} value={p.id}>{p.name}</option>)}
      </select>
    </label>
    {dashboard ? <small>{en ? 'Filters and groups apply to all widgets.' : '필터와 그룹을 모든 위젯에 적용합니다.'}</small>
      : missing && <p role="status">{en ? 'Select a chart metric again.' : '차트 지표를 다시 선택해 주세요.'}</p>}
  </div>;
}

const palette = ['#2264c8', '#008572', '#c77609', '#8854ca', '#c34664', '#3885a5'];

function Plot({ scale, rows, line, index }: { index: number; scale: ReturnType<typeof chartScale>; rows: Summary[]; line: boolean }) {
  const { points, zero } = scale;
  const width = Math.max(points.length * 80, 240);
  const x = (index: number) => (index + .5) * 100 / points.length + '%';
  const base = 24 + zero * 126;
  return <svg aria-hidden="true" width="100%" height="204" style={{ minWidth: width }}>
    <line x1="0" x2="100%" y1={base} y2={base} stroke="currentColor" opacity=".6" strokeDasharray="3 3"/>
    {points.map((point, i) => {
      const previous = points[i - 1];
      const y = 24 + (point?.y ?? zero) * 126;
      const { name, values } = rows[i];
      const label = name.length <= 4 ? (i + 1) + ' · ' + name : String(i + 1);
      return <g key={i}>
        <title>{name} · {values[index].value}</title>
        {point && <g fill="var(--plot)">
          {line && previous && <line x1={x(i - 1)} x2={x(i)} y1={24 + previous.y * 126} y2={y}
            stroke="var(--plot)" strokeWidth="2" />}
          {line || y === base
            ? <circle cx={x(i)} cy={y} r="4" />
            : <rect x={x(i)} transform="translate(-14)" y={Math.min(base, y)} width="28" height={Math.abs(base - y)} rx="3" />}
        </g>}
        {values[index].value.length <= 8 && <text x={x(i)} y={y > base ? y + 16 : y - 10}
          textAnchor="middle" fill="currentColor">{values[index].value}</text>}
        <text x={x(i)} y="192" textAnchor="middle" fill="currentColor">{label}</text>
      </g>;
    })}
  </svg>;
}

function Donut({ scale }: { scale: ReturnType<typeof chartScale> }) {
  const en = useTranslation().i18n.language === 'en';
  if (scale.reason) return <p role="status">{scale.reason === 'negative'
    ? (en ? 'Negative values cannot be shown as shares.' : '음수가 있어 비중을 표시할 수 없습니다.')
    : (en ? 'At least one positive value is required.' : '비중을 표시하려면 양수가 하나 이상 필요합니다.')}</p>;
  return <svg aria-hidden="true" viewBox="-82 -82 164 164" width="192" className="db-ring">
    {scale.points.map((p, i) => {
      if (!p?.share) return null;
      const angle = (p.start + p.share / 2) * Math.PI * 2;
      return <g key={i}>
        <circle r="50" fill="none" stroke={palette[i % palette.length]} strokeWidth="21"
          pathLength="100" strokeDasharray={p.share * 100 + ' 100'} strokeDashoffset={-p.start * 100} transform="rotate(-90)" />
        {p.share >= .06 && <text x={Math.sin(angle) * 71} y={-Math.cos(angle) * 71}
          fill="currentColor" fontSize="11" textAnchor="middle" dominantBaseline="central">{i + 1}</text>}
      </g>;
    })}
  </svg>;
}

export function ChartView({ kind, result, group, index = 0 }: { index?: number; kind: ChartKind; result: GroupedRows; group?: Property }) {
  const en = useTranslation().i18n.language === 'en';
  const total = result.overall!;
  const metric = total.values[index];
  const title = metric.name + ' · ' + metrics[metric.metric][en ? 1 : 0];
  const rows = group ? result.groups.map(g => g.summary!) : [total];
  const scale = chartScale(rows.map(s => s.values[index].value));
  const share = kind === 'donut' && !scale.reason;
  const row = (summary: Summary, position?: number) => {
    const value = summary.values[index];
    const part = position === undefined ? undefined : scale.points[position];
    return <tr key={position}>
      <th scope="row">{position !== undefined && <span className="db-chart-key"
        style={share ? { borderColor: palette[position % palette.length] } : undefined}>{position + 1}</span>}{summary.name}</th>
      <td>{value.value}</td>
      {share && <td>{part?.percentage ?? '—'}</td>}
      <td>{summary.size}</td><td>{value.empty}</td><td>{value.errors}</td>
    </tr>;
  };
  return <figure className="db-chart" data-chart={kind}>
    <figcaption>{chartLabels[kind][en ? 1 : 0]} · {title}</figcaption>
    {!total.size && <p role="status">{en ? 'No rows match.' : '해당하는 행이 없습니다.'}</p>}
    {kind === 'number' && <strong>{total.name} · {metric.value}</strong>}
    <div className="db-scroll" role="region" aria-label={title} tabIndex={0}>
      {total.size > 0 && (kind === 'donut' ? <Donut scale={scale} />
        : kind !== 'number' && <Plot index={index} scale={scale} rows={rows} line={kind === 'line'} />)}
      <table aria-label={title}>
        <thead><tr>
          <th scope="col">{group?.name ?? (en ? 'Scope' : '범위')}</th>
          <th scope="col">{title}</th>
          {share && <th scope="col">{en ? 'Share' : '비중'}</th>}
          <th scope="col">{en ? 'Rows' : '행'}</th>
          <th scope="col">{en ? 'Empty' : '빈 값'}</th>
          <th scope="col">{en ? 'Errors' : '오류'}</th>
        </tr></thead>
        <tbody>{rows.map(row)}</tbody>
        {group && <tfoot>{row(total)}</tfoot>}
      </table>
    </div>
    <small>{en ? 'Empty cells and errors are excluded.' : '빈 값과 오류를 제외한 집계입니다.'}
      {share && (en ? ' Shares use the sum of group results.' : ' 비중은 각 그룹 결과의 합을 기준으로 합니다.')}</small>
  </figure>;
}
