import { useEffect, useRef, useState, type ReactNode } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from 'react-i18next';
import { ArrowUp, ArrowDown, ChartColumn, ListFilter, RotateCcw, Search, X } from 'lucide-react';
import { Modal } from '../Common';
import { DashboardView } from './DashboardView';
import { newDashboard } from './dashboard';
import { ChartCreator, chartName, newChart, type ChartDraft } from './ChartCreator';
import { ChartView, ChartSettings } from './ChartView';
import { chartLabels, isChart } from './chart';
import { GroupSettings } from './TableSummary';
import { groupRows, tones, type GroupedRows } from './tableGroups';
import type { RuleColor, DatabaseChange, DatabaseView, ViewRule, ViewSettings } from './commands';
import type { Page, PageControls, Property } from './editor';
import { category, needsValue, operators, queryRows, validRule } from './tableQuery';

type Props = {
  source: Page; rows: Page[]; view: PageControls; ready: boolean;
  canShare: boolean; children: (rows: Page[], result: GroupedRows, settings: ViewSettings) => ReactNode;
};
const blank: ViewSettings = { name: '', kind: 'table', search: '', matchAny: false, filters: [], sorts: [] };
type PickView = { id: string } | { name: string; shared: boolean };
type Mode = 'new' | 'edit' | 'delete' | 'chart';

function useLabel() {
  const { i18n } = useTranslation();
  return (ko: string, en: string) => i18n.language === 'en' ? en : ko;
}

export function TableViews(props: Props) {
  const { source } = props;
  // 탭을 다시 열 때 불러올 ID만 보관한다. 이름·검색어·조건은 항상 서버 권한을 통과해야 한다.
  const key = 'docs.table.' + source.sourceId;
  const [pick, choose] = useState<PickView>(() => {
    try { return { id: sessionStorage.getItem(key) ?? '' }; } catch { return { id: '' }; }
  });
  const current = source.views?.find(v => 'id' in pick ? v.id === pick.id
    : v.shared === pick.shared && v.settings.name === pick.name);
  const id = current?.id ?? '';
  if (!('id' in pick) || pick.id !== id) choose({ id });
  useEffect(() => {
    try {
      if (id) sessionStorage.setItem(key, id);
      else sessionStorage.removeItem(key);
    } catch { /* 브라우저 저장이 차단되면 현재 화면에서만 선택을 유지한다. */ }
  }, [key, id]);
  // 같은 보기에서 열이나 선택지가 바뀌어도 직접 펼친 표는 유지한다.
  // 표시 선택은 검색·저장 설정에 넣지 않고 권한 순번과 함께 폐기한다.
  const [display, setDisplay] = useState<{ id: string; full: boolean }>();
  // 다른 기기의 저장·삭제, 권한 회수 또는 참조 삭제 시 이전 초안을 새 설정에 덮어쓰지 않는다.
  const refs = source.properties?.map(p => [p.id, p.options?.map(o => o.id).sort()]).sort();
  return <TableQuery {...props} key={JSON.stringify([current, refs, props.canShare, props.view.canEdit])}
    current={current} choose={choose} fullTable={display?.id === id ? display.full : Boolean(current)}
    showTable={full => setDisplay({ id, full })} />;
}

function TableQuery({ source, view, rows, ready, canShare, current, choose, fullTable, showTable, children }:
  Props & { current?: DatabaseView; choose: (pick: PickView) => void; fullTable: boolean; showTable: (full: boolean) => void }) {
  const label = useLabel();
  const fields: Property[] = [{ id: source.titlePropertyId!, kind: 'text', name: label('제목', 'Title') },
    ...(source.properties ?? []).filter(p => p.kind !== 'button')];
  const [settings, set] = useState(current?.settings ?? blank);
  const summarize = settings.kind === 'table' && (source.properties?.length ?? 0) > 1;
  const [expanded, expand] = useState(false);
  const [mode, manage] = useState<Mode>();
  const { filters, sorts, search, matchAny } = settings;
  const { aggregates = [], colors = [], groupBy } = settings;
  const [removed, markRemoved] = useState(current?.missingMetric ?? false);
  const dashboard = settings.kind === 'dashboard';
  const chart = isChart(settings.kind);
  const missingMetric = removed || aggregates.length === 0;
  const board = settings.kind === 'board';
  const schedule = settings.kind === 'calendar' || settings.kind === 'timeline';
  const map = settings.kind === 'map';
  const locations = fields.filter(p => p.kind === 'location' || p.kind === 'place');
  const location = locations.find(p => p.id === settings.locationBy);
  const dates = fields.filter(p => p.kind === 'date' || p.kind === 'dateRange');
  const date = dates.find(p => p.id === settings.dateBy);
  const lanes = fields.filter(p => p.kind === 'status' || p.kind === 'select');
  const basis = lanes.find(p => p.id === groupBy);
  const switchKind = (kind: ViewSettings['kind']) => {
    if (kind === 'table') showTable(true);
    const lane = basis ?? lanes.find(p => p.kind === 'status') ?? lanes[0];
    const dateBy = kind === 'calendar' || kind === 'timeline'
      ? (schedule ? date?.id : dates[0]?.id) : undefined;
    const locationBy = kind === 'map' ? locations[0]?.id : undefined;
    const next = { ...settings, kind, dateBy, locationBy, widgets: undefined };
    const lost = dashboard ? settings.widgets?.[0]?.aggregate === undefined : removed;
    markRemoved(lost);
    if (kind === 'dashboard' || (!chart && isChart(kind))) {
      const numeric = fields.find(p => category(p) === 'number');
      const defaults = [{ propertyId: (numeric ?? fields[0]).id, operator: numeric ? 'sum' : 'count', value: '' }];
      const rules = aggregates.length || lost ? aggregates : defaults;
      const grouped = groupBy ?? (kind === 'number' ? undefined : (lane ?? fields[0]).id);
      const config = kind === 'dashboard'
        ? newDashboard(rules, isChart(settings.kind) ? settings.kind : 'bar', lost)
        : { aggregates: rules };
      set({ ...next, groupBy: grouped, ...config });
    } else set({ ...next, groupBy: kind === 'board' ? lane?.id : groupBy });
  };
  const incomplete = dashboard && (!settings.widgets?.length || settings.widgets.length > 8 ||
    settings.widgets.some(w => w.aggregate === undefined || !aggregates[w.aggregate]));
  const missing = incomplete || (chart && missingMetric) || (board && !basis) || (schedule && !date) || (map && !location);
  const invalidRules = [...filters, ...colors].some(rule => !validRule(fields.find(f => f.id === rule.propertyId)!, rule));
  const invalid = missing || invalidRules;
  const { i18n } = useTranslation();
  const lang = i18n.language === 'en' ? 'en' : 'ko';
  const queried = queryRows(rows, source, view.pages, fields, settings, lang);
  const visible = settings.kind === 'feed' && !sorts.length ? [...queried].reverse() : queried;
  const result = groupRows(visible, source, view.pages, fields, settings, lang);
  const extra = aggregates.length + colors.length + (groupBy && !board ? 1 : 0);
  const count = filters.length + sorts.length + extra;
  const canModify = current && view.canEdit && (!current.shared || canShare);
  const clear = () => set({ ...blank, name: settings.name, kind: settings.kind, dateBy: settings.dateBy,
    locationBy: settings.locationBy, widgets: settings.widgets, aggregates: dashboard ? aggregates : chart && !missingMetric ? aggregates.slice(0, 1) : undefined, groupBy: board ? groupBy : undefined });
  const edit = (group: 'filters' | 'sorts' | 'colors' | 'aggregates', index: number, rule?: ViewRule) => {
    if (group === 'aggregates' && index === 0) markRemoved(!rule);
    const rules = [...(settings[group] ?? [])];
    if (rule) rules[index] = rule;
    else rules.splice(index, 1);
    set({ ...settings, [group]: rules });
  };
  const move = (i: number, step: number) => {
    const ordered = [...colors];
    [ordered[i], ordered[i + step]] = [ordered[i + step], ordered[i]];
    set({ ...settings, colors: ordered });
  };
  const ruleRow = (rule: ViewRule, i: number, sort: boolean) => {
    const group = rule.color ? 'colors' : sort ? 'sorts' : 'filters';
    const prop = fields.find(p => p.id === rule.propertyId)!;
    const type = category(prop);
    const title = (rule.color ? label('색 규칙', 'Color rule') : sort ? label('정렬', 'Sort') : label('필터', 'Filter')) + ' ' + (i + 1);
    const ops: Record<string, string> = {
      asc: label('오름차순', 'Ascending'), desc: label('내림차순', 'Descending'),
      contains: label('포함', 'Contains'), equals: label('같음', 'Equals'),
      gt: type === 'date' ? label('이후', 'After') : label('보다 큼', 'Greater than'),
      lt: type === 'date' ? label('이전', 'Before') : label('보다 작음', 'Less than'),
      has: label('선택 항목', 'Includes'), checked: label('선택됨', 'Checked'),
      unchecked: label('해제됨', 'Unchecked'), empty: label('비어 있음', 'Empty'),
      present: label('값 있음', 'Not empty'),
    };
    const update = (value: string) => edit(group, i, { ...rule, value });
    return <div className="db-rule" key={title}>
      <select aria-label={title + label(' 속성', ' property')} value={rule.propertyId} onChange={e => {
        const field = fields.find(p => p.id === e.target.value)!;
        edit(group, i, { ...rule, propertyId: field.id, operator: sort ? rule.operator : operators(field)[0], value: '' });
      }}>
        {fields.map(p => <option key={p.id} value={p.id}
          disabled={sort && sorts.some((r, index) => index !== i && r.propertyId === p.id)}>{p.name}</option>)}
      </select>
      <select aria-label={title + label(' 기준', ' operator')} value={rule.operator}
        onChange={e => edit(group, i, { ...rule, operator: e.target.value, value: '' })}>
        {(sort ? ['asc', 'desc'] : operators(prop)).map(op => <option key={op} value={op}>{ops[op]}</option>)}
      </select>
      {rule.operator === 'has' ? (
        <select aria-label={title + label(' 값', ' value')} value={rule.value} onChange={e => update(e.target.value)}>
          <option value="">{label('선택하세요', 'Select')}</option>
          {prop.options?.map(o => <option key={o.id} value={o.id}>{o.name}</option>)}
        </select>
      ) : needsValue(rule.operator) && (
        <input type={type === 'date' ? 'date' : 'text'} inputMode={type === 'number' ? 'decimal' : undefined}
          maxLength={type === 'number' ? 128 : 200} aria-label={title + label(' 값', ' value')}
          value={rule.value} onChange={e => update(e.target.value)} />
      )}
      {rule.color && <>
        <select aria-label={title + label(' 색상', ' color')} value={rule.color}
          onChange={e => edit('colors', i, { ...rule, color: e.target.value as RuleColor })}>
          {Object.entries(tones).map(([key, names]) => <option key={key} value={key}>{names[lang === 'en' ? 1 : 0]}</option>)}
        </select>
        <button aria-label={title + label(' 위로', ' up')} disabled={!i} onClick={() => move(i, -1)}>
          <ArrowUp size={16} aria-hidden />
        </button>
        <button aria-label={title + label(' 아래로', ' down')} disabled={i + 1 === colors.length} onClick={() => move(i, 1)}>
          <ArrowDown size={16} aria-hidden />
        </button>
      </>}
      <button aria-label={title + label(' 제거', ' remove')} onClick={() => edit(group, i)}>
        <X size={16} aria-hidden />
      </button>
    </div>;
  };
  const nextSort = fields.find(p => !sorts.some(s => s.propertyId === p.id));
  return <>
    <div className="db-views" data-summary={summarize && !fullTable} role="group" aria-label={source.title + label(' 표 보기', ' table views')}>
      <div className="db-view-tools">
        <select aria-label={label('보기 선택', 'Select view')} value={current?.id ?? ''}
          onChange={e => choose({ id: e.target.value })}>
          <option value="">{label('기본 표', 'Default table')}</option>
          {source.views?.map(v => <option key={v.id} value={v.id}>
            {v.shared ? label('공용', 'Shared') : label('개인', 'Private')} · {v.settings.name}
          </option>)}
        </select>
        <select aria-label={label('보기 형식', 'View layout')} value={settings.kind}
          onChange={e => switchKind(e.target.value as ViewSettings['kind'])}>
          <option value="table">{label('표', 'Table')}</option>
          <option value="list">{label('목록', 'List')}</option>
          <option value="gallery">{label('갤러리', 'Gallery')}</option>
          <option value="board">{label('보드', 'Board')}</option>
          <option value="calendar">{label('캘린더', 'Calendar')}</option>
          <option value="timeline">{label('타임라인', 'Timeline')}</option>
          {Object.entries(chartLabels).map(([kind, names]) =>
            <option value={kind} key={kind}>{names[lang === 'en' ? 1 : 0]}</option>)}
          <option value="dashboard">{label('대시보드', 'Dashboard')}</option>
          <option value="map">{label('지도', 'Map')}</option>
          <option value="feed">{label('피드', 'Feed')}</option>
        </select>
        <label className="db-search">
          <Search aria-hidden size={16} />
          <input type="search" aria-label={label('표 검색', 'Search table')} placeholder={label('제목과 속성 검색', 'Search titles and properties')}
            maxLength={200} value={search} onChange={e => set({ ...settings, search: e.target.value })} />
        </label>
        <span aria-live="polite">{visible.length} / {rows.length}</span>
        <button className="drive-btn chart-create" aria-haspopup="dialog" disabled={invalidRules || (view.canEdit && !ready)}
          onClick={() => manage('chart')}>
          <ChartColumn size={17} aria-hidden />{label('차트 만들기', 'Create chart')}
        </button>
        {summarize && <button className="drive-btn db-summary-toggle" onClick={() => showTable(!fullTable)}>
          {fullTable ? label('행 요약', 'Summary') : label('전체 표', 'Full table')}
        </button>}
        <button aria-expanded={expanded} className="drive-btn db-filter" onClick={() => expand(!expanded)}>
          <ListFilter size={16} aria-hidden />
          <span className="db-filter-label">{label('보기 설정', 'View settings')}</span>
          <span className="db-filter-name">{label('필터', 'Filters')}</span>{count > 0 && ' (' + count + ')'}
        </button>
        {(search || count > 0) && <button aria-label={extra ? label('모든 보기 설정 초기화', 'Clear all view settings') : label('검색·필터·정렬 초기화', 'Clear search, filters and sorts')}
          onClick={clear}><RotateCcw size={16} aria-hidden /></button>}
      </div>
      {(chart || dashboard) && <ChartSettings dashboard={dashboard} fields={fields} aggregates={aggregates} groupBy={groupBy} missing={missingMetric}
        setGroup={id => set({ ...settings, groupBy: id })}
        select={rules => { markRemoved(false); set({ ...settings, aggregates: rules }); }} />}
      {board && <div className="db-board-basis">
        {lanes.length > 0 && <label>{label('보드 기준', 'Board column')}
          <select aria-label={label('보드 기준', 'Board column')} value={basis?.id ?? ''} onChange={e => set({ ...settings, groupBy: e.target.value })}>
            {!basis && <option value="" disabled>{label('선택하세요', 'Select')}</option>}
            {lanes.map(p => <option key={p.id} value={p.id}>{p.name}</option>)}
          </select>
        </label>}
        {!basis && <p role="status">{lanes.length
          ? label('보드 기준을 다시 선택해 주세요.', 'Select a board column again.')
          : label('보드에는 상태나 단일 선택 속성이 필요합니다. 원본에서 속성을 추가해 주세요.',
            'Add a status or single-select property to the source to use the board.')}</p>}
      </div>}
      {map && <div className="db-board-basis">
        {locations.length > 0 && <label>{label('핀 기준', 'Pin property')}
          <select aria-label={label('핀 기준', 'Pin property')} value={location?.id ?? ''}
            onChange={e => set({ ...settings, locationBy: e.target.value })}>
            {!location && <option value="" disabled>{label('선택하세요', 'Select')}</option>}
            {locations.map(p => <option key={p.id} value={p.id}>{p.name}</option>)}
          </select>
        </label>}
        {!location && <p role="status">{locations.length
          ? label('핀 기준을 다시 선택해 주세요.', 'Select a pin property again.')
          : label('원본에서 위치나 장소 속성을 추가해 주세요.', 'Add a location or place property to the source.')}</p>}
      </div>}
      {schedule && <div className="db-board-basis">
        {dates.length > 0 && <label>{label('날짜 기준', 'Date property')}
          <select aria-label={label('날짜 기준', 'Date property')} value={date?.id ?? ''}
            onChange={e => set({ ...settings, dateBy: e.target.value })}>
            {!date && <option value="" disabled>{label('선택하세요', 'Select')}</option>}
            {dates.map(p => <option key={p.id} value={p.id}>{p.name}</option>)}
          </select>
        </label>}
        {!date && <p role="status">{dates.length
          ? label('날짜 기준을 다시 선택해 주세요.', 'Select a date property again.')
          : label('원본에서 날짜나 기간 속성을 추가해 주세요.', 'Add a date or date range property to the source.')}</p>}
      </div>}
      {expanded && <div className="db-view-options">
        {filters.length > 0 && <select aria-label={label('필터 결합', 'Combine filters')} value={matchAny ? 'or' : 'and'}
          onChange={e => set({ ...settings, matchAny: e.target.value === 'or' })}>
          <option value="and">{label('모두 만족 (AND)', 'All (AND)')}</option>
          <option value="or">{label('하나 이상 만족 (OR)', 'Any (OR)')}</option>
        </select>}
        {filters.map((rule, i) => ruleRow(rule, i, false))}
        {filters.some(rule => fields.some(p => p.kind === 'dateRange' && p.id === rule.propertyId)) &&
          <small>{label('기간은 시작일로 비교합니다.', 'Ranges use the start date.')}</small>}
        {sorts.length > 0 && <small>{label('위에서부터 차례로 정렬합니다. 빈 값은 마지막에 표시합니다.', 'Sorts run in order. Empty values appear last.')}</small>}
        {sorts.map((rule, i) => ruleRow(rule, i, true))}
        {!dashboard && <GroupSettings hideGroup={board || chart} fields={fields} groupBy={groupBy} aggregates={aggregates}
          setGroup={id => set({ ...settings, groupBy: id })} edit={(i, rule) => edit('aggregates', i, rule)} />}
        {colors.length > 0 && <small>{label('위에서 처음 일치한 규칙으로 행에 색을 표시합니다.', 'The first matching rule colors the row.')}</small>}
        {colors.map((rule, i) => ruleRow(rule, i, false))}
        {invalid && !missing && <small role="alert">{label('필터와 색 규칙의 값을 확인해 주세요.', 'Check filter and color rule values.')}</small>}
        <div className="db-view-tools">
          <button className="drive-btn" disabled={filters.length >= 8}
            onClick={() => edit('filters', filters.length, { propertyId: fields[0].id, operator: 'contains', value: '' })}>
            {label('필터 추가', 'Add filter')}</button>
          <button className="drive-btn" disabled={!nextSort || sorts.length >= 8}
            onClick={() => nextSort && edit('sorts', sorts.length, { propertyId: nextSort.id, operator: 'asc', value: '' })}>
            {label('정렬 추가', 'Add sort')}</button>
          <button className="drive-btn" disabled={colors.length >= 8}
            onClick={() => edit('colors', colors.length, { color: 'blue', propertyId: fields[0].id, operator: 'contains', value: '' })}>
            {label('색 규칙 추가', 'Add color rule')}</button>
          {canModify && <>
            <button className="drive-btn" disabled={!ready || invalid} onClick={() => manage('edit')}>{label('보기 편집', 'Edit view')}</button>
            <button className="drive-btn" disabled={!ready} onClick={() => manage('delete')}>{label('보기 삭제', 'Delete view')}</button>
          </>}
          {view.canEdit && <button className="drive-btn primary" disabled={!ready || invalid}
            onClick={() => manage('new')}>{label('새 보기 저장', 'Save new view')}</button>}
        </div>
        <small>{view.canEdit
          ? label('저장 전에는 이 화면에만 적용됩니다. 검색어는 개인 보기에만 저장됩니다.', 'Changes are temporary until saved. Only private views save searches.')
          : label('이 화면에서만 적용됩니다. 편집 권한이 있어야 보기를 저장할 수 있습니다.', 'Changes are temporary. Saving requires edit access.')}</small>
      </div>}
    </div>
    {dashboard ? <DashboardView settings={settings} fields={fields} result={result} change={set} />
      : isChart(settings.kind)
      ? !missingMetric && <ChartView kind={settings.kind} result={result} group={fields.find(p => p.id === groupBy)} />
      : children(visible, result, settings)}
    {mode && createPortal(<ViewDialog mode={mode} current={current} settings={settings} source={source}
      fields={fields} rows={rows} apply={draft => { markRemoved(false); set(draft); }}
      view={view} ready={ready} canShare={canShare} choose={choose} close={() => manage(undefined)} />, document.body)}
  </>;
}

function ViewDialog({ mode, current, settings, source, view, ready, canShare, fields, rows, apply, choose, close }:
  Pick<Props, 'source' | 'view' | 'ready' | 'canShare' | 'rows'> & { mode: Mode; current?: DatabaseView; settings: ViewSettings;
    fields: Property[]; apply: (draft: ChartDraft) => void; choose: (pick: PickView) => void; close: () => void }) {
  const label = useLabel();
  const en = useTranslation().i18n.language === 'en';
  const create = mode === 'new' || mode === 'chart';
  const remove = mode === 'delete';
  const [draft, update] = useState(() => mode === 'chart' ? newChart(settings, fields) : undefined);
  const [entered, rename] = useState(create ? undefined : settings.name);
  const [shared, share] = useState(!create && Boolean(current?.shared));
  const [busy, pending] = useState(false);
  const submitting = useRef(false);
  const [failed, fail] = useState(false);
  const [seq] = useState(view.headSeq);
  const names = new Set(source.views?.filter(v => v.shared === shared).map(v => v.settings.name.trim().toLowerCase()));
  const name = entered ?? (draft ? chartName(draft.kind, en, names) : '');
  const duplicate = create && names.has(name.trim().toLowerCase());
  const temporary = draft && !view.canEdit;
  const stale = (!draft && (seq !== view.headSeq || !view.canEdit)) || (shared && !canShare);
  const disabled = !temporary && (!ready || busy || stale || !name.trim() || duplicate);
  const title = draft ? label('차트 만들기', 'Create chart') : remove ? label('보기 삭제', 'Delete view') : mode === 'new'
    ? label('새 보기 저장', 'Save new view') : label('보기 편집', 'Edit view');
  const cancel = () => { if (!submitting.current) close(); };
  const savedSearch = shared ? '' : settings.search;
  const controls = temporary ? <small>{label('보기 전용입니다. 이 화면에만 차트를 적용할 수 있습니다.',
    'Read only. You can apply this chart to the current screen only.')}</small> : <>
    <label className="view-name">{label('보기 이름', 'View name')}
      <input autoFocus={!draft} required maxLength={80} value={name} disabled={busy}
        onChange={e => { rename(e.target.value); fail(false); }} />
    </label>
    {create && canShare && <label>{label('공유 범위', 'Visibility')}
      <select value={shared ? 'shared' : 'private'} disabled={busy} onChange={e => { share(e.target.value === 'shared'); fail(false); }}>
        <option value="private">{label('개인', 'Private')}</option>
        <option value="shared">{label('공용', 'Shared')}</option>
      </select>
    </label>}
    <small>{shared
      ? label('이름과 필터 값 등 보기 설정은 다른 회원과 공유합니다. 검색어는 제외합니다.', 'The name, filter values and other settings are shared. Search text is excluded.')
      : label('이름·검색어와 모든 보기 설정은 나에게만 저장됩니다.', 'The name, search and all view settings are private.')}</small>
  </>;
  return <Modal title={title} close={cancel}>
    <form className={'page-form db-form' + (draft ? ' chart-creator' : '')} onSubmit={e => {
      e.preventDefault();
      if (disabled || !source.sourceId || submitting.current) return;
      if (draft && temporary) { apply(draft); close(); return; }
      const change: DatabaseChange = remove
        ? { action: 'deleteView', viewId: current!.id, shared, confirm: true }
        : { action: 'saveView', viewId: create ? undefined : current?.id, shared,
          settings: { ...(draft ?? settings), name: name.trim(), search: savedSearch } };
      submitting.current = true;
      const accepted = view.run({ action: 'database', sourceId: source.sourceId, change }, error => {
        submitting.current = false;
        pending(false);
        if (error) { fail(true); return; }
        choose(remove ? { id: '' } : { name: name.trim(), shared });
        close();
      });
      if (!accepted) submitting.current = false;
      pending(accepted);
      fail(!accepted);
    }}>
      {remove ? <p>{name}{label(' 보기를 삭제할까요? 원본 행과 속성은 유지됩니다.', ' will be deleted. Rows and properties are preserved.')}</p>
        : draft ? <ChartCreator draft={{ ...draft, search: savedSearch }} fields={fields} source={source} rows={rows}
          pages={view.pages} busy={busy} update={next => update({ ...next, search: settings.search })}>{controls}</ChartCreator>
        : controls}
      {duplicate && <p role="alert">{label('같은 이름의 보기가 있습니다. 다른 이름을 입력해 주세요.', 'A view with this name already exists. Choose another name.')}</p>}
      {(failed || (stale && !busy)) && <p role="alert">{label('이름과 최신 보기 설정을 확인한 뒤 다시 시도해 주세요.', 'Check the name and latest settings, then try again.')}</p>}
      <div className="drive-controls">
        <button type="button" className="drive-btn" disabled={busy} onClick={cancel}>{label('취소', 'Cancel')}</button>
        <button className="drive-btn primary" disabled={disabled}>{remove ? label('삭제 확인', 'Confirm deletion')
          : temporary ? label('이 화면에 적용', 'Apply temporarily') : draft ? label('차트 저장', 'Save chart') : label('보기 저장', 'Save view')}</button>
      </div>
    </form>
  </Modal>;
}
