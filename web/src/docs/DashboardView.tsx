import { useLayoutEffect, useRef } from 'react';
import { useTranslation } from 'react-i18next';
import { ArrowDown, ArrowUp, Plus, X } from 'lucide-react';
import { ChartView, MetricSelect } from './ChartView';
import { chartLabels } from './chart';
import { panels, dashboardSettings, type Panel } from './dashboard';
import type { ChartKind, ViewSettings } from './commands';
import type { Property } from './editor';
import type { GroupedRows } from './tableGroups';
import './dashboard.css';

export function DashboardView({ fields, settings, result, change }: {
  fields: Property[]; settings: ViewSettings; result: GroupedRows; change: (next: ViewSettings) => void;
}) {
  const en = useTranslation().i18n.language === 'en';
  const { widgets = [], aggregates = [] } = settings;
  const items = panels(widgets, aggregates);
  const group = fields.find(p => p.id === settings.groupBy);
  const controls = useRef<(HTMLSelectElement | null)[]>([]);
  const add = useRef<HTMLButtonElement>(null);
  const focus = useRef<number | null>(null);
  useLayoutEffect(() => {
    if (focus.current === null) return;
    (controls.current[focus.current] ?? add.current)?.focus();
    focus.current = null;
  }, [widgets]);
  const update = (next: Panel[], target?: number) => {
    focus.current = target ?? null;
    change({ ...settings, ...dashboardSettings(next) });
  };
  const move = (i: number, to: number) => {
    const next = [...items];
    [next[i], next[to]] = [next[to], next[i]];
    update(next, to);
  };
  const edit = (i: number, panel: Panel) => update(items.map((p, j) => i === j ? panel : p));
  return <section aria-label={en ? 'Dashboard' : '대시보드'} className="db-dashboard">
    <div className="db-heading">
      <strong>{en ? 'Widgets' : '위젯'} · {items.length} / 8</strong>
      <button ref={add} className="drive-btn" disabled={items.length >= 8} onClick={() =>
        update([...items, { kind: 'bar', metric: aggregates[0] }], items.length)}>
        <Plus size={16} aria-hidden />{en ? 'Add widget' : '위젯 추가'}</button>
    </div>
    {!items.length && <p role="status">{en ? 'Add a widget to save the dashboard.' : '위젯을 추가하면 대시보드를 저장할 수 있습니다.'}</p>}
    <div className="db-widget-grid">
      {items.map((item, i) => {
        const name = (en ? 'Widget ' : '위젯 ') + (i + 1);
        return <section key={i} className="db-widget" aria-label={name}>
          <div className="db-widget-tools">
            <strong>{name}</strong>
            <button aria-label={name + (en ? ' move up' : ' 위로')} disabled={!i} onClick={() => move(i, i - 1)}>
              <ArrowUp aria-hidden size={17} /></button>
            <button aria-label={name + (en ? ' move down' : ' 아래로')} disabled={i === items.length - 1} onClick={() => move(i, i + 1)}>
              <ArrowDown aria-hidden size={17} /></button>
            <button aria-label={name + (en ? ' remove' : ' 제거')} onClick={() =>
              update(items.filter((_, j) => i !== j), Math.min(i, items.length - 2))}>
              <X aria-hidden size={17} /></button>
          </div>
          <div className="db-widget-choices">
            <select ref={el => { controls.current[i] = el; }} aria-label={name + (en ? ' type' : ' 유형')}
              value={item.kind} onChange={e => edit(i, { ...item, kind: e.target.value as ChartKind })}>
              {Object.entries(chartLabels).map(([kind, labels]) =>
                <option key={kind} value={kind}>{labels[en ? 1 : 0]}</option>)}
            </select>
            <MetricSelect fields={fields} name={name + (en ? ' metric' : ' 지표')} selected={item.metric}
              choose={metric => edit(i, { ...item, metric })} />
          </div>
          {item.metric ? <ChartView kind={item.kind} result={result} group={group} index={widgets[i].aggregate} />
            : <p role="status">{en ? 'Select a metric or remove this widget.' : '지표를 선택하거나 이 위젯을 제거해 주세요.'}</p>}
        </section>;
      })}
    </div>
  </section>;
}
