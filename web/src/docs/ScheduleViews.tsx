import { useEffect, useLayoutEffect, useRef, useState, type DragEvent, type CSSProperties } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from 'react-i18next';
import { CalendarArrowUp, ChevronLeft, ChevronRight, LockKeyhole, Pencil } from 'lucide-react';
import { ScheduleRule } from './TaskLinks';
import { Modal } from '../Common';
import { sourceActive } from './SourceLinks';
import { ColorMark, SummaryContent } from './TableSummary';
import type { Page, PageControls, Property } from './editor';
import type { GroupedRows } from './tableGroups';
import { calendarDate, displayField } from './propertyFields';
import { intersect, isoDay, monthWindow, nextMonth, readDates, shiftDates, weekday } from './schedule';
import { localDay } from './tableQuery';
import './schedule.css';

type Props = GroupedRows & {
  documentId: string; source: Page; basis: Property; view: PageControls; ready: boolean;
  timeline: boolean; edit: (rowId: string) => void;
};
type Move = { id: string; seq: number; before: string; date: string };
const dragType = 'application/x-naru-schedule';
const now = () => localDay(new Date().toISOString());

function useToday() {
  const [today, update] = useState(now);
  useEffect(() => {
    const d = new Date();
    const midnight = new Date(d.getFullYear(), d.getMonth(), d.getDate() + 1);
    const timer = window.setTimeout(() => update(now()), midnight.valueOf() - d.valueOf() + 50);
    return () => window.clearTimeout(timer);
  }, [today]);
  return today;
}

export function ScheduleViews({ documentId, source, basis, view, ready, timeline, edit, groups, overall, highlights }: Props) {
  const en = useTranslation().i18n.language === 'en';
  const today = useToday();
  const [month, show] = useState(today.slice(0, 7));
  const [drag, hold] = useState<Move>();
  const [over, hover] = useState<number>();
  const [move, select] = useState<Move>();
  const root = useRef<HTMLDivElement>(null);
  const restore = useRef<string | undefined>(undefined);
  useLayoutEffect(() => {
    if (!move && restore.current && ready) {
      const button = root.current?.querySelector<HTMLButtonElement>('[data-plan-row="' + restore.current + '"]');
      (button ?? root.current)?.focus();
      restore.current = undefined;
    }
  }, [move, ready]);
  const { days, weeks, start, end } = monthWindow(month);
  const names = en ? ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'] : [...'일월화수목금토'];
  const allowed = !basis.readOnly && view.canEdit && sourceActive(source, view.pages);
  const writable = (row: Page) => allowed && row.state === 'active' && !row.rowReadOnly;
  const active = move && view.pages.find(r => r.sourceId === source.sourceId && r.rowId === move.id);
  const release = () => { hold(undefined); hover(undefined); };
  const value = (row: Page) => {
    const raw = row.values?.[basis.id];
    return typeof raw === 'string' ? raw : '';
  };
  const begin = (row: Page): Move => {
    const before = value(row);
    return { id: row.rowId!, seq: view.headSeq, before, date: before.slice(0, 10) };
  };
  const grip = (row: Page) => ({
    draggable: ready && writable(row),
    onDragStart(e: DragEvent) {
      if (!ready || !writable(row)) { e.preventDefault(); return; }
      e.stopPropagation();
      e.dataTransfer.setData(dragType, 'move');
      e.dataTransfer.effectAllowed = 'move';
      hold(begin(row));
    },
    onDragEnd: release,
  });
  const controls = (row: Page) => {
    if (!writable(row)) return <LockKeyhole size={14} aria-label={en ? 'Read only' : '읽기 전용'} />;
    const draft = begin(row);
    return <div className="db-plan-tools">
      <button disabled={!ready} aria-label={row.title + (en ? ' · Edit dates' : ' · 일정 편집')}
        onClick={() => edit(draft.id)}><Pencil size={14} aria-hidden /></button>
      <button disabled={!ready} {...grip(row)} data-plan-row={draft.id}
        aria-label={row.title + (en ? ' · Move schedule' : ' · 일정 이동')} onClick={() => select(draft)}><CalendarArrowUp aria-hidden size={15} />{en ? 'Move' : '이동'}</button>
    </div>;
  };
  const label = (row: Page) => {
    const mark = highlights.get(row.id);
    return <>
      <a data-page-link="" href={'/docs/' + documentId + '/pages/' + row.id} draggable={false}>{row.title}</a>
      {mark && <ColorMark highlight={mark} />}
    </>;
  };
  // 좌표는 실제 날짜 그리드 안에서만 해석한다. 바깥 드래그·이전 순번은 받지 않는다.
  const dropZone = (first: number, count: number) => {
    const target = (e: DragEvent<HTMLDivElement>) => {
      if (!drag || !ready || !allowed || drag.seq !== view.headSeq || !e.dataTransfer.types.includes(dragType)) return;
      const rect = e.currentTarget.getBoundingClientRect();
      const day = first + Math.floor((e.clientX - rect.left) * count / rect.width);
      return day >= first && day < first + count && day >= start && day <= end ? day : undefined;
    };
    return {
      onDragOver(e: DragEvent<HTMLDivElement>) {
        const day = target(e);
        hover(day);
        if (day === undefined) return;
        e.preventDefault();
        e.dataTransfer.dropEffect = 'move';
      },
      onDragLeave(e: DragEvent<HTMLDivElement>) {
        if (!e.currentTarget.contains(e.relatedTarget as Node | null)) hover(undefined);
      },
      onDrop(e: DragEvent<HTMLDivElement>) {
        const day = target(e);
        if (!drag) return;
        e.preventDefault();
        if (day !== undefined && isoDay(day) !== drag.date) select({ ...drag, date: isoDay(day) });
        release();
      },
    };
  };
  const tick = (day: number) => {
    if (day < start || day > end) return <div className="db-plan-pad" key={day} />;
    const date = isoDay(day);
    return <time key={day} dateTime={date} title={date} aria-label={date}
      aria-current={date === today ? 'date' : undefined} className={day === over ? 'is-over' : undefined}>
      {timeline && <small>{names[weekday(day)]}</small>}{day - start + 1}
    </time>;
  };
  const prev = nextMonth(month, -1), next = nextMonth(month, 1);
  const heading = timeline ? (en ? 'Timeline' : '타임라인') : (en ? 'Calendar' : '캘린더');
  return <div className="db-schedule" ref={root} tabIndex={-1} role="group" aria-label={heading}>
    <div className="db-month-nav">
      <button disabled={!prev} onClick={() => show(prev)} aria-label={en ? 'Previous month' : '이전 달'}><ChevronLeft size={18} /></button>
      <input aria-label={en ? 'Displayed month' : '표시 월'} type="month" min="0001-01" max="9999-12" value={month}
        onChange={e => { if (calendarDate(e.target.value + '-01')) show(e.target.value); }} />
      <button disabled={!next} onClick={() => show(next)} aria-label={en ? 'Next month' : '다음 달'}><ChevronRight size={18} /></button>
      <button onClick={() => show(today.slice(0, 7))}>{en ? 'Today' : '오늘'}</button>
      <span aria-live="polite">{month} · {basis.name}</span>
    </div>
    {overall && <small>{en ? 'Totals include all filtered rows, including other months and unscheduled rows.'
      : '집계는 다른 달과 일정 없는 행을 포함한 전체 필터 결과입니다.'}</small>}
    {groups.map(group => {
      const entries = group.rows.map(row => ({ row, span: readDates(value(row)) }));
      const booked = entries.flatMap(({ row, span }) => {
        const part = span && intersect(span, start, end);
        return part ? [{ row, part }] : [];
      });
      const unset = entries.filter(item => !item.span);
      const elsewhere = entries.find(item => item.span && !intersect(item.span, start, end));
      return <section key={group.key} aria-label={group.summary?.name}>
        {group.summary && <SummaryContent summary={group.summary} />}
        {!booked.length && <div className="db-plan-empty">
          {en ? 'No events this month.' : '이달에 표시할 일정이 없습니다.'}
          {elsewhere?.span && <button onClick={() => show(isoDay(elsewhere.span!.start).slice(0, 7))}>
            {en ? 'Go to ' : '일정으로 이동 · '}{isoDay(elsewhere.span.start)}</button>}
        </div>}
        <div className="db-plan-scroll" tabIndex={0} role="group" aria-label={month + ' ' + heading}>
          {timeline ? <div className="db-time" style={{ '--days': days.length } as CSSProperties}>
            <div className="db-time-line">
              <strong>{en ? 'Schedule' : '일정'}</strong>
              <div className="db-axis" {...dropZone(start, days.length)}>{days.map(tick)}</div>
            </div>
            {booked.map(({ row, part }) => <div className="db-time-line" key={row.id} data-tone={highlights.get(row.id)?.color}>
              <div className="db-time-name">{label(row)}<small>{displayField(basis.kind, value(row))}</small>{controls(row)}</div>
              <div className="db-track" {...dropZone(start, days.length)}>
                <span className="db-time-bar" {...grip(row)} title={displayField(basis.kind, value(row))}
                  style={{ gridColumn: (part.from - start + 1) + ' / span ' + (part.to - part.from + 1) }}
                  data-before={part.before} data-after={part.after}>
                  {part.before && '‹'}{part.to - part.from + 1}{en ? 'd' : '일'}{part.after && '›'}
                </span>
              </div>
            </div>)}
          </div> : <div className="db-calendar">
            <div className="db-day-names">{names.map(name => <strong key={name}>{name}</strong>)}</div>
            {weeks.map(week => <div key={week} className="db-week" {...dropZone(week, 7)}>
              {Array.from({ length: 7 }, (_, i) => tick(week + i))}
              {booked.map(({ row, part }) => {
                const segment = intersect({ start: part.from, end: part.to }, week, week + 6);
                if (!segment) return null;
                return <div key={row.id} className="db-plan-event" {...grip(row)} data-tone={highlights.get(row.id)?.color}
                  title={displayField(basis.kind, value(row))}
                  style={{ gridColumn: (segment.from - week + 1) + ' / span ' + (segment.to - segment.from + 1) }}>
                  {label(row)}
                  <small>{displayField(basis.kind, value(row))}</small>
                  {controls(row)}
                </div>;
              })}
            </div>)}
          </div>}
        </div>
        {unset.length > 0 && <details open className="db-unscheduled">
          <summary>{en ? 'Unscheduled' : '일정 없음'} · {unset.length}</summary>
          {unset.map(({ row }) => <div key={row.id} data-tone={highlights.get(row.id)?.color}>{label(row)}{controls(row)}</div>)}
        </details>}
      </section>;
    })}
    {overall && <SummaryContent summary={overall} />}
    {move && active && writable(active) && createPortal(
      <ScheduleDialog row={active} move={move} basis={basis} view={view} ready={ready} en={en}
        close={date => {
          if (date) show(date.slice(0, 7));
          restore.current = move.id;
          select(undefined);
        }} />, document.body)}
  </div>;
}

function ScheduleDialog({ move, row, basis, view, ready, en, close }: {
  move: Move; row: Page; basis: Property; view: PageControls; ready: boolean; en: boolean; close: (date?: string) => void;
}) {
  const [date, choose] = useState(move.date);
  const [busy, pending] = useState(false);
  const [failure, fail] = useState('');
  const range = basis.kind === 'dateRange';
  const span = readDates(move.before);
  const value = shiftDates(span, date, range);
  const invalid = failure === 'INVALID_TASK_LINK';
  const stale = Boolean(failure && !invalid) || view.headSeq !== move.seq;
  const disabled = stale || busy || !ready || !value || value === move.before;
  const cancel = () => { if (!busy) close(); };
  return <Modal title={en ? 'Move schedule' : '일정 이동'} close={cancel}>
    <div className="page-form db-form">
      <strong>{row.title} · {basis.name}</strong>
      <p>{move.before ? displayField(basis.kind, move.before) : en ? 'Unscheduled' : '일정 없음'}</p>
      <ScheduleRule rows={view.pages} row={row} field={basis.id} />
      <label>{en ? 'New start date' : '새 시작일'}
        <input type="date" min="0001-01-01" max="9999-12-31" disabled={busy || stale}
          value={date} onChange={e => { choose(e.target.value); fail(''); }} />
      </label>
      {value && <p aria-live="polite">{displayField(basis.kind, value)}
        {range && ' · ' + (span ? span.end - span.start + 1 : 1) + (en ? ' d' : '일')}</p>}
      {date && !value && <p role="alert">{en ? 'Date is outside the supported range.' : '이동할 수 있는 날짜 범위를 벗어났습니다.'}</p>}
      {invalid && !stale && <p role="alert">{en
        ? 'Start after all predecessors finish and check the date range.'
        : '선행 작업이 모두 끝난 뒤로 시작일을 정하고 날짜 범위를 확인하세요.'}</p>}
      {stale && !busy && <p role="alert">{en ? 'Check the latest row and try again.' : '최신 행을 확인한 뒤 다시 이동해 주세요.'}</p>}
      <div className="drive-controls">
        <button className="drive-btn" disabled={busy} onClick={cancel}>{en ? 'Cancel' : '취소'}</button>
        <button className="drive-btn primary" disabled={disabled} onClick={() => {
          if (disabled || !value || !row.sourceId) return;
          const accepted = view.run({ action: 'database', sourceId: row.sourceId,
            change: { action: 'setValue', rowId: move.id, propertyId: basis.id, value } }, error => {
            pending(false);
            if (error) fail(error);
            else close(date);
          });
          pending(accepted);
          fail(accepted ? '' : 'NOT_READY');
        }}>{en ? 'Confirm move' : '이동 확인'}</button>
      </div>
    </div>
  </Modal>;
}
