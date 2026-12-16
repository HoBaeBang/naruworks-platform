import { useState } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from 'react-i18next';
import { ArrowUpRight, CalendarDays, ListTree, Plus, Unlink } from 'lucide-react';
import { Modal } from '../Common';
import type { Page, PageControls } from './editor';
import type { TaskLink } from './commands';
import { sourceActive } from './SourceLinks';
import './tasks.css';

const labels = {
  parent: ['상위 작업', 'Parent'],
  child: ['하위 작업', 'Subtask'],
  predecessor: ['선행 작업', 'Predecessor'],
  successor: ['후속 작업', 'Successor'],
};
type Direction = keyof typeof labels;
const directions = Object.keys(labels) as Direction[];
const writable = (p: Page) => p.state === 'active' && !p.rowReadOnly;

export function ScheduleRule({ rows, row, field }: { rows?: Page[]; row?: Page; field: string }) {
  const en = useTranslation().i18n.language === 'en';
  if (row && !row.taskLinks?.some(l => l.dateBy === field) &&
    !rows?.some(p => p.taskLinks?.some(l => l.relatedId === row.rowId && l.dateBy === field))) return null;
  return <p className="db-task-rule">{en
    ? 'Start after the latest predecessor ends. Overlapping successors move to the next day and keep their duration. They never move earlier. Empty dates stay empty.'
    : '가장 늦게 끝나는 선행 작업의 다음 날부터 시작할 수 있습니다. 일정이 겹치는 후속 작업만 기간을 유지해 차례로 뒤로 밉니다. 앞당기거나 빈 날짜를 채우지 않습니다.'}</p>;
}

export function TaskLinks({ row, rows, source, documentId, view, ready }: {
  row: Page; rows: Page[]; source: Page; documentId: string; view: PageControls; ready: boolean;
}) {
  const en = useTranslation().i18n.language === 'en';
  const [seq, open] = useState<number>();
  const [direction, choose] = useState<Direction>('predecessor');
  const [target, select] = useState('');
  const [dateBy, basis] = useState('');
  const [saving, pending] = useState(false);
  const [failed, fail] = useState(false);
  const name = (key: Direction) => labels[key][en ? 1 : 0];
  const title = en ? 'Link task' : '작업 연결';
  const unlink = en ? 'Unlink' : '연결 해제';
  const editable = view.canEdit && !source.structureLocked && writable(row) && sourceActive(source, view.pages);
  const dates = source.properties?.filter(p => p.kind === 'date' || p.kind === 'dateRange') ?? [];
  const fields = dates.filter(p => !p.readOnly);
  const options = rows.filter(p => p.rowId !== row.rowId && writable(p));
  const dependency = direction === 'predecessor' || direction === 'successor';
  const reverse = direction === 'child' || direction === 'successor';
  const kind = dependency ? 'predecessor' : 'parent';
  const disabled = !ready || saving;
  const stale = seq !== view.headSeq;
  const items = rows.flatMap(p => (p.taskLinks ?? []).flatMap(link => {
    const incoming = link.relatedId === row.rowId;
    if (!incoming && p.rowId !== row.rowId) return [];
    const other = incoming ? p : rows.find(r => r.rowId === link.relatedId);
    const side: Direction = incoming ? (link.kind === 'parent' ? 'child' : 'successor') : link.kind;
    const field = dates.find(d => d.id === link.dateBy);
    return other && (!link.dateBy || field) ? [{ side, other, link, owner: p, field }] : [];
  }));
  const candidates = options.filter(p => !items.some(i => i.side === direction && i.other.id === p.id) &&
    (direction !== 'parent' || !items.some(i => i.side === 'parent')) &&
    (direction !== 'child' || !p.taskLinks?.some(l => l.kind === 'parent')));
  const valid = candidates.some(p => p.rowId === target) && (!dependency || !dateBy || fields.some(f => f.id === dateBy));
  const error = failed && <p role="alert">{en
    ? 'Check for a cycle, a duplicate or a date outside the supported range. Review access and try again.'
    : '순환·중복 연결, 날짜 범위와 편집 권한을 확인하고 다시 시도해 주세요.'}</p>;
  function save(rowId: string, link: TaskLink, active: boolean) {
    if (disabled || !editable || !source.sourceId) return;
    fail(false);
    pending(true);
    if (!view.run({
      action: 'database', sourceId: source.sourceId, change: { action: 'setTaskLink', rowId, ...link, active },
    }, code => {
      pending(false);
      fail(Boolean(code));
      if (!code) open(undefined);
    })) {
      pending(false);
      fail(true);
    }
  }
  function close() {
    if (!saving) { open(undefined); fail(false); }
  }
  if (!items.length && !editable) return null;
  return <section className="db-tasks" aria-label={en ? 'Related tasks' : '관련 작업'}>
    <div className="db-heading">
      <span><ListTree size={17} aria-hidden />{en ? 'Related tasks' : '관련 작업'}</span>
      {editable && <button className="drive-btn" disabled={disabled || !options.length} onClick={() => {
        open(view.headSeq); choose('predecessor'); basis(fields[0]?.id ?? ''); select(''); fail(false);
      }}><Plus size={16} aria-hidden />{title}</button>}
    </div>
    {!items.length && <p>{en ? 'Link subtasks and predecessors from this table.' : '같은 표의 행을 하위 작업이나 선행 작업으로 연결하세요.'}</p>}
    {directions.map(dir => items.filter(item => item.side === dir).map(({ other, link, owner, field }) =>
      <div className="db-task" key={dir + other.id}>
        <span>{name(dir)}</span>
        <div>
          <a data-page-link="" href={'/docs/' + documentId + '/pages/' + other.id}>
            {other.title} <ArrowUpRight size={14} aria-hidden />
          </a>
          {field && <small><CalendarDays size={14} aria-hidden /> {field.name}</small>}
        </div>
        {editable && writable(other) && !field?.readOnly && <button disabled={disabled}
          aria-label={name(dir) + ' · ' + other.title + ' · ' + unlink}
          onClick={() => save(owner.rowId!, link, false)}><Unlink aria-hidden size={15} />{unlink}</button>}
      </div>,
    ))}
    {seq === undefined && error}
    {seq !== undefined && editable && createPortal(<Modal title={title} close={close}>
      <form className="page-form db-form" onSubmit={e => {
        e.preventDefault();
        if (disabled || stale || !valid) return;
        save(reverse ? target : row.rowId!, { relatedId: reverse ? row.rowId! : target, kind,
          dateBy: dependency && dateBy ? dateBy : undefined }, true);
      }}>
        <strong>{row.title}</strong>
        <label>{en ? 'Relation' : '작업 관계'}
          <select autoFocus disabled={saving || stale} value={direction} onChange={e => {
            choose(e.target.value as Direction); select(''); fail(false);
          }}>
            {directions.map(d => <option key={d} value={d}>{name(d)}</option>)}
          </select>
        </label>
        <label>{en ? 'Related row' : '연결할 행'}
          <select required disabled={saving || stale} value={target} onChange={e => { select(e.target.value); fail(false); }}>
            <option value="">{candidates.length ? (en ? 'Select a row' : '행 선택') : en ? 'No available rows' : '연결할 수 있는 행이 없습니다'}</option>
            {candidates.map(p => <option value={p.rowId} key={p.id}>{p.title}</option>)}
          </select>
        </label>
        {dependency && <label>{en ? 'Sync dates by' : '일정 연동'}
          <select disabled={saving || stale} value={dateBy} onChange={e => { basis(e.target.value); fail(false); }}>
            <option value="">{en ? 'No date sync' : '연동 안 함'}</option>
            {fields.map(f => <option key={f.id} value={f.id}>{f.name}</option>)}
          </select>
        </label>}
        {dependency && dateBy && <ScheduleRule field={dateBy} />}
        {stale ? <p role="alert">{en ? 'The document changed. Reopen to review.' : '문서가 변경되었습니다. 창을 다시 열어 확인하세요.'}</p> : error}
        <div className="drive-controls">
          <button className="drive-btn" disabled={saving} type="button" onClick={close}>{en ? 'Cancel' : '취소'}</button>
          <button className="drive-btn primary" disabled={disabled || stale || !valid}>{title}</button>
        </div>
      </form>
    </Modal>, document.body)}
  </section>;
}
