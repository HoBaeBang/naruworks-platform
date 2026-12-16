import { useState } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from 'react-i18next';
import { ArrowUpRight, CircleCheck, MoveRight, Plus } from 'lucide-react';
import { Modal } from '../Common';
import { sourceActive } from './SourceLinks';
import { calendarDate, displayField } from './propertyFields';
import type { Page, Property } from './editor';
import type { DatabaseChange, Sprint } from './commands';
import type { SprintProps } from './Sprints';

function useLabel() {
  const en = useTranslation().i18n.language === 'en';
  return (ko: string, english: string) => en ? english : ko;
}

type Action = { seq: number } & (
  | { kind: 'create' }
  | { kind: 'edit' | 'start' | 'finish' | 'delete'; sprint: Sprint }
  | { kind: 'move'; row: Page }
);
function statusOption(row: Page, field?: Property) {
  const value = field && row.values?.[field.id];
  return Array.isArray(value) ? field?.options?.find(o => value.includes(o.id)) : undefined;
}
function dateText(row: Page, field?: Property) {
  const value = field && row.values?.[field.id];
  return field && typeof value === 'string' ? displayField(field.kind, value) : '';
}

export default function SprintPanel({ source, rows, view, ready, documentId }: SprintProps) {
  const label = useLabel();
  const [selection, choose] = useState('all');
  const [mine, filter] = useState(false);
  const [statusId, statusBy] = useState<string>();
  const [dateId, dateBy] = useState<string>();
  const [action, ask] = useState<Action>();
  const sprints = source.sprints ?? [];
  const current = sprints.find(s => s.id === selection);
  const group = current ? selection : selection === 'none' ? 'none' : 'all';
  const statuses = source.properties?.filter(p => p.kind === 'status') ?? [];
  const dates = source.properties?.filter(p => p.kind === 'date' || p.kind === 'dateRange') ?? [];
  const status = statusId ? statuses.find(p => p.id === statusId) : statuses[0];
  const date = dateId ? dates.find(p => p.id === dateId) : dates[0];
  const enabled = view.canEdit && !source.structureLocked && sourceActive(source, view.pages);
  const manage = enabled && (view.isOwner || (source.sharedStructureEditable !== false && !source.rowsLimited && !source.columnsLimited));
  const seq = view.headSeq;
  const writable = (p: Page) => enabled && !p.rowReadOnly && p.state === 'active';
  const stages = { active: label('진행 중', 'Active'), planned: label('예정', 'Planned'), closed: label('종료', 'Closed') };
  const names = new Map(sprints.map(s => [s.id, s.name]));
  const backlog = label('미배정', 'Unassigned');
  const visible = rows.filter(p => (!mine || p.myTask) && (group === 'all' || (p.sprintId ?? 'none') === group));
  const done = visible.filter(p => statusOption(p, status)?.stage === 'done').length;
  const percentage = Math.round(done * 100 / (visible.length || 1));
  const active = sprints.find(s => s.state === 'active');
  const headings = {
    create: label('스프린트 만들기', 'Create sprint'), edit: label('일정 편집', 'Edit sprint'),
    start: label('스프린트 시작', 'Start sprint'), finish: label('스프린트 종료', 'Finish sprint'),
    delete: label('스프린트 삭제', 'Delete sprint'), move: label('작업 이동', 'Move task'),
  };
  return <div className="sprint-body">
      <div className="sprint-controls">
        <select aria-label={label('스프린트 선택', 'Select sprint')} value={group} onChange={e => choose(e.target.value)}>
          <option value="all">{label('전체 작업', 'All tasks')}</option>
          <option value="none">{backlog}</option>
          {sprints.map(s => <option key={s.id} value={s.id}>{stages[s.state]} · {s.name}</option>)}
        </select>
        <label><input type="checkbox" checked={mine} onChange={e => filter(e.target.checked)} />{label('내 작업만', 'My tasks only')}</label>
        {manage && <button className="drive-btn" disabled={!ready} onClick={() => ask({ kind: 'create', seq })}>
          <Plus size={15} aria-hidden />{headings.create}</button>}
      </div>
      {current && <div className="sprint-header">
        <strong>{current.name}</strong>
        <span>{current.startsOn} – {current.endsOn}</span>
        {manage && <div className="sprint-controls">
          {(['edit', 'start', 'finish', 'delete'] as const).map(kind => {
            const allowed = { edit: current.state !== 'closed', start: current.state === 'planned' && !active,
              finish: current.state === 'active', delete: current.state !== 'active' && !rows.some(r => r.sprintId === current.id) };
            return allowed[kind] && <button className="drive-btn" key={kind} disabled={!ready}
              onClick={() => ask({ kind, sprint: current, seq })}>{headings[kind]}</button>;
          })}
        </div>}
      </div>}
      <div className="sprint-controls">
        {([[statuses, status, statusBy, label('상태 기준', 'Status column')],
          [dates, date, dateBy, label('일정 기준', 'Schedule column')]] as const).map(([fields, field, update, name]) =>
          fields.length > 0 &&
          <label key={name}>{name}
            <select value={field?.id ?? ''} onChange={e => update(e.target.value)}>
              <option disabled value="">{label('다시 선택', 'Select again')}</option>
              {fields.map(p => <option key={p.id} value={p.id}>{p.name}</option>)}
            </select>
          </label>)}
      </div>
      <div className="sprint-summary" role="status">
        <span>{label('표시한 작업', 'Visible tasks')} {visible.length}</span>
        {status ? <>
          <progress aria-label={label('진행률', 'Progress')} value={percentage} max="100" />
          <strong>{label('완료', 'Done')} {done}/{visible.length} · {percentage}%</strong>
        </> : <span>{label('진행률을 보려면 상태 열이 필요합니다.', 'A status column is needed for progress.')}</span>}
      </div>
      <ul>{visible.map(p => {
        const option = statusOption(p, status);
        const sprint = names.get(p.sprintId ?? '');
        const schedule = dateText(p, date);
        return <li key={p.id}>
          <div>
            <a data-page-link="" href={'/docs/' + documentId + '/pages/' + p.id}>{p.title} <ArrowUpRight size={14} aria-hidden /></a>
            <div className="sprint-facts">
              {group === 'all' && <small>{sprint ?? backlog}</small>}
              {status && <small data-done={option?.stage === 'done'}>
                {option?.stage === 'done' && <CircleCheck size={14} aria-hidden />}{option?.name ?? label('상태 없음', 'No status')}</small>}
              {date && <small>{schedule || label('일정 없음', 'No date')}</small>}
            </div>
          </div>
          {writable(p) && (p.sprintId || sprints.some(s => s.state !== 'closed')) &&
            <button className="drive-btn" aria-label={p.title + ' · ' + headings.move} disabled={!ready}
              onClick={() => ask({ kind: 'move', row: p, seq })}><MoveRight size={15} aria-hidden />{label('이동', 'Move')}</button>}
        </li>;
      })}</ul>
      {!visible.length && <p>{label('표시할 작업이 없습니다.', 'No tasks to show.')}</p>}
      <p>{label('이 표의 열람 가능한 행을 기준으로 합니다. 스프린트 기간을 바꿔도 행의 날짜는 유지됩니다.',
        'Only accessible rows in this table are included. Changing sprint dates keeps row dates intact.')}</p>
    {action && (action.kind === 'move' ? rows.some(p => p.id === action.row.id && writable(p)) : manage) &&
      createPortal(<SprintDialog title={headings[action.kind]} action={action} source={source}
        view={view} ready={ready} close={() => ask(undefined)} />, document.body)}
  </div>;
}

function SprintDialog({ action, title, source, ready, view, close }: {
  action: Action; title: string; close: () => void;
} & Pick<SprintProps, 'source' | 'ready' | 'view'>) {
  const label = useLabel();
  const sprint = 'sprint' in action ? action.sprint : undefined;
  const row = action.kind === 'move' ? action.row : undefined;
  const [name, rename] = useState(sprint?.name ?? '');
  const [startsOn, start] = useState(sprint?.startsOn ?? '');
  const [endsOn, end] = useState(sprint?.endsOn ?? '');
  const [destination, choose] = useState(row?.sprintId ?? '');
  const [saving, pending] = useState(false);
  const [error, fail] = useState('');
  const draft = action.kind === 'create' || action.kind === 'edit';
  const stale = view.headSeq !== action.seq;
  const invalid = draft && (!name.trim() || !calendarDate(startsOn) || !calendarDate(endsOn) || startsOn > endsOn);
  const blocked = saving || stale || !ready || invalid || (row && destination === (row.sprintId ?? ''));
  function save() {
    if (blocked || !source.sourceId) return;
    let change: DatabaseChange;
    if (action.kind === 'move') {
      change = { action: 'assignSprint', rowId: action.row.rowId!, sprintId: destination || null };
    } else if (action.kind === 'create' || action.kind === 'edit') {
      change = { action: 'saveSprint', name: name.trim(), startsOn, endsOn, sprintId: sprint?.id };
    } else {
      change = { action: 'changeSprint', sprintId: action.sprint.id, transition: action.kind };
    }
    fail('');
    pending(true);
    if (!view.run({ action: 'database', sourceId: source.sourceId, change }, code => {
      pending(false);
      if (code) fail(code);
      else close();
    })) {
      pending(false);
      fail('NOT_READY');
    }
  }
  return <Modal title={title} close={() => { if (!saving) close(); }}>
    <form className="page-form db-form" onSubmit={e => { e.preventDefault(); save(); }}>
      <strong>{row?.title ?? sprint?.name ?? source.title}</strong>
      {draft && <>
        <label>{label('스프린트 이름', 'Sprint name')}
          <input required maxLength={80} value={name} disabled={saving || stale} onChange={e => rename(e.target.value)} /></label>
        <label>{label('시작일', 'Start date')}
          <input required type="date" min="0001-01-01" max="9999-12-31" value={startsOn}
            disabled={saving || stale} onChange={e => start(e.target.value)} /></label>
        <label>{label('종료일', 'End date')}
          <input required type="date" min={startsOn || '0001-01-01'} max="9999-12-31" value={endsOn}
            disabled={saving || stale} onChange={e => end(e.target.value)} /></label>
        <p>{label('시작과 종료는 직접 선택합니다. 이 기간은 작업 날짜를 바꾸지 않습니다.',
          'Start and finish the sprint manually. These dates do not change task dates.')}</p>
      </>}
      {row && <label>{label('이동할 스프린트', 'Destination sprint')}
        <select value={destination} disabled={saving || stale} onChange={e => choose(e.target.value)}>
          <option value="">{label('미배정', 'Unassigned')}</option>
          {source.sprints?.filter(s => s.state !== 'closed' || s.id === row.sprintId).map(s =>
            <option key={s.id} value={s.id} disabled={s.state === 'closed'}>{s.name}</option>)}
        </select>
      </label>}
      {action.kind === 'start' && <p>{label('한 표에서 한 번에 한 스프린트만 진행할 수 있습니다.',
        'Only one sprint can be active in this table.')}</p>}
      {action.kind === 'finish' && <p>{label('기존 배정은 유지됩니다. 종료 후에는 새 작업을 추가할 수 없습니다. 미완료 작업은 다른 스프린트나 미배정으로 옮길 수 있습니다.',
        'Assigned tasks stay here. You cannot add tasks after closing. Move unfinished tasks to another sprint or leave them unassigned.')}</p>}
      {action.kind === 'delete' && <p>{label('빈 스프린트를 삭제합니다. 되돌릴 수 없습니다.', 'Delete this empty sprint? This cannot be undone.')}</p>}
      {(stale || error) && <p role="alert">{stale ? label('문서가 변경되었습니다. 창을 다시 열어 주세요.', 'The document changed. Reopen to review.')
        : error === 'NAME_CONFLICT' ? label('이미 사용 중인 이름입니다.', 'This name is in use.')
        : label('스프린트 상태와 권한을 확인하고 다시 시도해 주세요.', 'Check sprint state and permissions and try again.')}</p>}
      <div className="drive-controls">
        <button type="button" className="drive-btn" disabled={saving} onClick={close}>{label('취소', 'Cancel')}</button>
        <button className="drive-btn primary" disabled={blocked}>{draft ? label('저장', 'Save') : title}</button>
      </div>
    </form>
  </Modal>;
}
