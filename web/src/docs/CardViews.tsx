import { useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from 'react-i18next';
import { ArrowRightLeft, FileText, GripVertical, LockKeyhole } from 'lucide-react';
import { Modal } from '../Common';
import { sourceActive } from './SourceLinks';
import { ThreadButton } from './PageThreads';
import { threadRow } from './threadProperty';
import { FeedReactions } from './FeedReactions';
import { ColorMark, SummaryContent } from './TableSummary';
import type { DatabaseChange, ViewSettings } from './commands';
import type { Page, PageControls, Property } from './editor';
import type { GroupedRows } from './tableGroups';

type Props = GroupedRows & {
  documentId: string; source: Page; view: PageControls; ready: boolean; empty: boolean;
  settings: ViewSettings; cell: (row: Page, prop: Property) => ReactNode;
};
type Move = { rowId: string; from: string; seq: number; to?: string };

export function CardViews({ documentId, source, view, ready, settings, groups, overall, highlights, cell, empty }: Props) {
  const en = useTranslation().i18n.language === 'en';
  const [drag, hold] = useState<Move>();
  const [over, hover] = useState<string>();
  const [move, select] = useState<Move>();
  const lanes = useRef<HTMLDivElement>(null);
  const restore = useRef<string | undefined>(undefined);
  // 승인 뒤 행의 열이 바뀌면 원래 버튼이 사라진다. 같은 행으로 초점을 돌리고,
  // 필터에서 빠졌다면 키보드로 이동할 수 있는 보드에 초점을 둔다.
  useLayoutEffect(() => {
    if (!move && restore.current && ready) {
      const board = lanes.current;
      const button = board?.querySelector<HTMLButtonElement>('[data-move-row="' + restore.current + '"]');
      (button ?? board)?.focus();
      restore.current = undefined;
    }
  }, [move, ready]);
  const props = source.properties ?? [];
  const feed = settings.kind === 'feed';
  const react = feed && view.canEdit && !view.checkingColumns && sourceActive(source, view.pages);
  const board = settings.kind === 'board';
  const basis = board ? props.find(p => p.id === settings.groupBy && (p.kind === 'select' || p.kind === 'status')) : undefined;
  const layout = board && !basis ? 'list' : settings.kind;
  const fields = props.filter(p => p !== basis);
  const primary = fields.find(p => p.kind === 'status' || p.kind === 'select' || p.kind === 'date');
  const text = feed && fields.find(p => p.kind === 'text');
  const records = feed ? fields.filter(p => p.kind === 'createdBy' || p.kind === 'createdAt') : [];
  const rest = fields.filter(p => p !== text && !records.includes(p));
  const ordered = primary ? [primary, ...rest.filter(p => p !== primary)] : rest;
  const limit = feed ? (text ? 1 : 2) : layout === 'gallery' ? 3 : layout === 'list' ? 1 : 2;
  const allowed = Boolean(basis && !basis.readOnly && view.canEdit && sourceActive(source, view.pages));
  const movable = (row: Page) => allowed && row.state === 'active' && !row.rowReadOnly;
  const active = move && view.pages.find(row => row.sourceId === source.sourceId && row.rowId === move.rowId);
  const validDrag = drag && ready && drag.seq === view.headSeq && allowed;
  const release = () => { hold(undefined); hover(undefined); };
  const card = (row: Page, from: string) => {
    const highlight = highlights.get(row.id);
    const title = <a data-page-link="" href={'/docs/' + documentId + '/pages/' + row.id} draggable={false}>
      <FileText size={16} aria-hidden />{row.title}
    </a>;
    const start = { rowId: row.rowId!, from, seq: view.headSeq };
    const show = (p: Property) => <div className="db-card-field" key={p.id}>
      <span>{p.name}</span>{cell(row, p)}
    </div>;
    return <article className="db-card" key={row.rowId} aria-label={row.title} data-tone={highlight?.color}>
      <div className="db-card-title">
        {title}
        {(row.rowReadOnly || row.state !== 'active') && <LockKeyhole size={15} aria-label={en ? 'Read only' : '읽기 전용'} />}
      </div>
      {records.length > 0 && <div className="db-feed-records">{records.map(show)}</div>}
      {highlight && <ColorMark highlight={highlight} />}
      {text && <div className="db-feed-text">{show(text)}</div>}
      {ordered.slice(0, limit).map(show)}
      {ordered.length > limit && <details>
        <summary>{en ? 'More properties' : '속성 더 보기'} · {ordered.length - limit}</summary>
        {ordered.slice(limit).map(show)}
      </details>}
      {feed && <FeedReactions row={row} view={view} ready={ready}
        editable={react && !row.rowReadOnly && row.state === 'active'} />}
      {feed && !view.checkingColumns && <ThreadButton feed row={threadRow(view,row,source)} documentId={documentId}
        pageId={row.id} title={row.title} sessionId={view.sessionId} />}
      {movable(row) && <button className="db-card-move" draggable={ready} data-move-row={row.rowId}
        disabled={!ready} aria-label={row.title + (en ? ' · Move card' : ' · 카드 이동')}
        onDragStart={e => {
          if (!ready) { e.preventDefault(); return; }
          // 드래그 데이터에는 행 이름·ID를 넣지 않고 현재 보드에서 시작한 이동만 허용한다.
          e.dataTransfer.setData('application/x-naru-card', 'move');
          e.dataTransfer.effectAllowed = 'move';
          hold(start);
        }}
        onDragEnd={release} onClick={() => select(start)}>
        <GripVertical aria-hidden size={16} />{en ? 'Move' : '이동'}<ArrowRightLeft aria-hidden size={15} />
      </button>}
    </article>;
  };
  return <div className="db-card-view" data-layout={layout}>
    {feed && <div className="db-feed-heading"><strong>{en ? 'Feed' : '피드'}</strong>
      <span>{settings.sorts.length ? (en ? 'Custom order' : '지정한 정렬 순서')
        : en ? 'Last row first' : '표의 마지막 행부터'}</span></div>}
    {empty && <p className="db-empty">{en ? 'No rows to show.' : '표시할 행이 없습니다.'}</p>}
    <div className="db-card-groups" ref={lanes} tabIndex={basis ? 0 : undefined}
      role={basis ? 'group' : undefined} aria-label={basis && (en ? 'Board columns' : '보드 열')}>
      {groups.map(({ key, rows, summary }) => <section key={key} aria-label={summary?.name}
        className={over === key && validDrag ? 'is-over' : undefined}
        onDragOver={e => {
          if (!validDrag || key === drag.from || !e.dataTransfer.types.includes('application/x-naru-card')) return;
          e.preventDefault();
          e.dataTransfer.dropEffect = 'move';
          hover(key);
        }}
        onDragLeave={e => {
          if (!e.currentTarget.contains(e.relatedTarget as Node | null)) hover(undefined);
        }}
        onDrop={e => {
          if (!drag) return;
          e.preventDefault();
          if (validDrag && key !== drag.from && e.dataTransfer.types.includes('application/x-naru-card'))
            select({ ...drag, to: key });
          release();
        }}>
        {summary && <SummaryContent summary={summary} />}
        <div className="db-cards">{rows.map(row => card(row, key))}</div>
      </section>)}
    </div>
    {overall && <SummaryContent summary={overall} />}
    {move && active && basis && movable(active) && createPortal(
      <MoveDialog row={active} move={move} basis={basis} view={view} source={source} ready={ready}
        close={() => { restore.current = move.rowId; select(undefined); }} />, document.body)}
  </div>;
}

function MoveDialog({ row, move, basis, view, source, ready, close }: {
  row: Page; move: Move; basis: Property; view: PageControls; source: Page; ready: boolean; close: () => void;
}) {
  const en = useTranslation().i18n.language === 'en';
  const [target, choose] = useState(move.to ?? move.from);
  const [busy, pending] = useState(false);
  const [failed, fail] = useState(false);
  const options = [...(basis.options ?? []), { id: 'empty', name: en ? 'Unassigned' : '미지정' }];
  const stale = view.headSeq !== move.seq || failed;
  const disabled = stale || !ready || busy || target === move.from || !options.some(o => o.id === target);
  const cancel = () => { if (!busy) close(); };
  return <Modal title={en ? 'Move card' : '카드 이동'} close={cancel}>
    <div className="page-form db-form">
      <strong>{row.title}</strong>
      <p>{basis.name} · {options.find(o => o.id === move.from)?.name}</p>
      <label>{en ? 'Move to' : '이동할 열'}
        <select disabled={busy || stale} value={target} onChange={e => choose(e.target.value)}>
          {options.map(o => <option key={o.id} value={o.id}>{o.name}</option>)}
        </select>
      </label>
      {stale && !busy && <p role="alert">{en ? 'Check the latest row and move again.' : '최신 행을 확인한 뒤 다시 이동해 주세요.'}</p>}
      <div className="drive-controls">
        <button className="drive-btn" disabled={busy} onClick={cancel}>{en ? 'Cancel' : '취소'}</button>
        <button className="drive-btn primary" disabled={disabled} onClick={() => {
          if (disabled || !source.sourceId) return;
          const ids = { propertyId: basis.id, rowId: move.rowId };
          const change: DatabaseChange = target === 'empty' ? { action: 'clearValue', ...ids }
            : { action: 'setValue', ...ids, value: [target] };
          const accepted = view.run({ action: 'database', sourceId: source.sourceId, change }, error => {
            pending(false);
            if (error) fail(true);
            else close();
          });
          pending(accepted);
          fail(!accepted);
        }}>{en ? 'Confirm move' : '이동 확인'}</button>
      </div>
    </div>
  </Modal>;
}
