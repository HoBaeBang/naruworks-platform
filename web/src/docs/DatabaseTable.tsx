import { lazy, Suspense, useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Ellipsis, Workflow, BadgeCheck, MousePointerClick, Calculator, Sigma, ArrowLeftRight, Paperclip, ArrowUpRight, LocateFixed, MapPin, UserRoundCheck, ListOrdered, Clock, History, UserRound, UserRoundPen, CalendarDays, CalendarRange, Link2, Mail, Phone, CircleDot, Database, FileText, Hash, ListChecks, LockKeyhole, Plus, SquareCheck, Tag, Type } from 'lucide-react';
import { displayField } from './propertyFields';
import { stageNames, rowRecords } from './commands';
import type { Page, PageControls, Property } from './editor';
import { ActionCell } from './PropertyAction';
import { CalculationCell } from './PropertyCalculation';
import { RelationCell } from './PropertyRelation';
import { FileCell, FileDialog } from './PropertyFile';
import { PropertyDialog, type Target } from './PropertyDialog';
import { DatabaseAccess } from './ColumnAccess';
import { PropertyOrder } from './PropertyOrder';
import { StructureAccess } from './StructureAccess';
import { StructureLock } from './StructureLock';
import { DatabaseDisplay, InlineRow } from './DatabaseDisplay';
import { sourceActive } from './SourceLinks';
import { TableSummary, ColorMark } from './TableSummary';
import { Sprints } from './Sprints';
import { TaskLinks } from './TaskLinks';
import { ScheduleViews } from './ScheduleViews';
import { CardViews } from './CardViews';
import { FormBuilder } from './FormBuilder';
import { TableViews } from './TableViews';
import { TableViewport } from './TableViewport';
import { ThreadButton } from './PageThreads';
import { threadRow, focusProperty } from './threadProperty';
import './database.css';

const Automations = lazy(() => import('./Automations'));
const RowTemplates = lazy(() => import('./RowTemplates'));
const MapView = lazy(() => import('./MapView'));

type Props = { rowSlot?: (node: HTMLDivElement | null) => void; linked?: boolean; embedded?: boolean; documentId: string; current?: Page; view: PageControls; ready: boolean };
const timeFormat = (locale: string) => ({
  date: new Intl.DateTimeFormat(locale, { year: 'numeric', month: '2-digit', day: '2-digit' }),
  clock: new Intl.DateTimeFormat(locale, {
    hour: '2-digit', minute: '2-digit', second: '2-digit', hourCycle: 'h23', timeZoneName: 'short',
  }),
});
const times = { ko: timeFormat('ko-KR'), en: timeFormat('en-US') };
const icons = {
  verification: BadgeCheck, button: MousePointerClick,
  formula: Calculator, rollup: Sigma, relation: ArrowLeftRight, file: Paperclip, text: Type, number: Hash, checkbox: SquareCheck, select: Tag, multiSelect: ListChecks, status: CircleDot,
  assignee: UserRoundCheck, autoNumber: ListOrdered, createdBy: UserRound, createdAt: Clock, editedBy: UserRoundPen, editedAt: History,
  date: CalendarDays, dateRange: CalendarRange, url: Link2, email: Mail, phone: Phone, location: LocateFixed, place: MapPin,
};

export function DatabaseTable({ rowSlot, documentId, current, view: parent, ready, linked, embedded: inline }: Props) {
  const embedded = inline || linked;
  // 현재 세션의 기준 블록·순번을 유지하고 표 명령을 선택한 원본에만 보낸다.
  const view: PageControls = embedded && current ? {
    ...parent,
    canEdit: parent.canEdit && sourceActive(current, parent.pages),
    run: (op, done) =>
      (op.action === 'database' || op.action === 'createRow' || op.action === 'uploadCell') &&
      op.sourceId === current.sourceId && parent.run({ ...op, ...(linked ? { linked } : { inline }) }, done),
    assignees: (row, prop, name, signal) => parent.assignees(row, prop, name, signal, current.id),
  } : parent;
  const { i18n } = useTranslation();
  const label = (ko: string, en: string) => (i18n.language === 'en' ? en : ko);
  const stages = stageNames[i18n.language === 'en' ? 'en' : 'ko'];
  const more = useRef<HTMLButtonElement>(null);
  const [expanded, expand] = useState(false);
  const [automation, showAutomation] = useState<number>();
  const [templates, showTemplates] = useState<number>();
  const [target, open] = useState<Target>();
  const accessSeq = Math.max(view.rowSeq, view.columnSeq);
  const [checkedSeq, checked] = useState(accessSeq);
  const source = current?.rowId ? view.pages.find((p) => p.id === current.parentId) : current;
  useEffect(() => {
    if (!current?.rowId || view.checkingColumns || !location.hash.startsWith('#doc-property-')) return;
    focusProperty(location.hash.slice('#doc-property-'.length));
    history.replaceState(history.state, '', location.pathname + location.search);
  }, [current?.rowId, view.checkingColumns]);
  if (!current?.sourceId && !target) return null;
  const structureLocked = source?.structureLocked ?? false;
  const sharedEditable = source?.sharedStructureEditable ?? true;
  const restricted = !view.isOwner && (!sharedEditable || Boolean(source?.columnsLimited || source?.rowsLimited));
  const canManage = !linked && view.canEdit && !restricted && !structureLocked;
  const properties = source?.properties ?? [];
  if (!view.checkingColumns && checkedSeq !== accessSeq) {
    checked(accessSeq);
    expand(false);
    showTemplates(undefined);
    showAutomation(undefined);
    if (target) {
      const visible =
        target.mode === 'create' ||
        properties.some((prop) => prop.id === target.propertyId && (target.mode === 'manage' || !prop.readOnly));
      const writable = target.mode === 'cell'
        ? view.pages.some((p) => p.rowId === target.rowId && !p.rowReadOnly)
        : !restricted;
      if (!source?.sourceId || !visible || !writable) open(undefined);
    }
  }
  const canShare = view.canEdit && !restricted && !structureLocked &&
    (view.isOwner || properties.every(p => p.kind !== 'relation' || p.canRollup));
  const order = !embedded && canManage && source?.sourceId && properties.length > 1 && !current?.rowReadOnly && (
    <PropertyOrder key={source.sourceId} sourceId={source.sourceId} properties={properties} view={view} ready={ready} />
  );
  // 요약은 이미 권한 확인을 거친 열 중 상태를 우선하며 원본 열 순서를 바꾸지 않는다.
  const primary = properties.find(p => p.kind === 'status') ?? properties.find(p => p.kind === 'select') ?? properties[0];
  const rows = source
    ? view.pages.filter(
        (page) => page.rowId && page.sourceId === source.sourceId && page.parentId === source.id,
      )
    : [];
  const header = (prop: Property) => {
    const Icon = icons[prop.kind];
    return (
      <>
        <Icon aria-hidden size={15} />
        {prop.name}
        {prop.readOnly && <small>{label('읽기 전용', 'Read only')}</small>}
      </>
    );
  };
  function cell(row: Page, prop: Property) {
    if (prop.kind === 'verification' || prop.kind === 'button') {
      return <ActionCell key={accessSeq} row={row} prop={prop} source={source!} view={view} ready={ready} />;
    }
    if (prop.kind === 'relation' && row.rowId) {
      return <RelationCell view={view} documentId={documentId} row={row} property={prop} ready={ready}
        open={() => open({ mode: 'cell', propertyId: prop.id, rowId: row.rowId! })} />;
    }
    if (prop.kind === 'file' && row.rowId) {
      return <FileCell
        documentId={documentId}
        row={row}
        property={prop}
        editable={view.canEdit && !row.rowReadOnly && !prop.readOnly && row.state === 'active'}
        ready={ready}
        open={() => open({ mode: 'cell', rowId: row.rowId!, propertyId: prop.id, file: true })}
      />;
    }
    const value = row.values?.[prop.id];
    if (prop.kind === 'formula' || prop.kind === 'rollup') {
      return <CalculationCell value={typeof value === 'string' ? value : undefined} />;
    }
    if (prop.kind in rowRecords) {
      if (value === '미확인' || typeof value !== 'string')
        return <div className="db-empty">{label('미확인', 'Unknown')}</div>;
      if (prop.kind === 'createdAt' || prop.kind === 'editedAt') {
        const format = times[i18n.language === 'en' ? 'en' : 'ko'];
        const instant = new Date(value);
        return (
          <div>
            <time dateTime={value}>
              {format.date.format(instant)}{' '}
              <span>{format.clock.format(instant)}</span>
            </time>
          </div>
        );
      }
      return <div>{value === '비회원' ? label('비회원','Guest') : value === '탈퇴 회원' ? label('탈퇴 회원', 'Former member') : value}</div>;
    }
    const unavailable = prop.kind === 'assignee' && value === '지정 불가';
    const selected = Array.isArray(value) ? prop.options?.filter((o) => value.includes(o.id)) : undefined;
    const text = Array.isArray(value)
      ? selected?.map((o) => o.stage ? o.name + ' (' + stages[o.stage] + ')' : o.name).join(', ')
      : typeof value === 'boolean'
        ? value
          ? label('선택됨', 'Checked')
          : label('해제됨', 'Unchecked')
        : unavailable ? label('지정 불가', 'Unavailable')
        : value === undefined ? label('비어 있음', 'Empty') : displayField(prop.kind, value);
    const content = selected ? (
      <span className="db-tags">
        {selected.map((o) => (
          <span
            key={o.id}
            className="db-tag"
            data-stage={o.stage}
            title={o.stage && stages[o.stage]}
          >
            {o.name}
          </span>
        ))}
      </span>
    ) : (
      <span className={value === undefined ? 'db-empty' : undefined}>{text}</span>
    );
    return view.canEdit && !row.rowReadOnly && !prop.readOnly && row.state === 'active' && row.rowId ? (
      <button
        disabled={!ready}
        aria-label={row.title + ' · ' + prop.name + ' · ' + text}
        onClick={() => open({ mode: 'cell', propertyId: prop.id, rowId: row.rowId! })}
      >
        {content}
      </button>
    ) : (
      <div>{content}</div>
    );
  }
  return (
    <div className={embedded ? "db-panel db-inline" : "db-panel"}>
      {!sharedEditable && view.canManagePages && (
        <div className="db-structure-status" role="status">
          <strong>{label('공유 편집자는 내용만 편집', 'Content-only access for shared editors')}</strong>
          <span>
            {label(
              'DB 속성과 구조 잠금은 문서 소유자만 변경할 수 있습니다.',
              'Only the document owner can change properties and structure locks.',
            )}
          </span>
        </div>
      )}
      {source?.rowsLimited && view.canEdit && (
        <div className="db-structure-status" role="status">
          {label(
            '행 권한이 적용되어 있습니다. 허용된 행만 편집할 수 있습니다.',
            'Row permissions apply. Only permitted rows can be edited.',
          )}
        </div>
      )}
      {source?.columnsLimited && view.canEdit && (
        <div className="db-structure-status" role="status">
          {label(
            '열 권한이 적용되어 있습니다. 편집 가능한 값과 행 내용만 변경할 수 있습니다.',
            'Column permissions apply. You can edit row content and permitted values.',
          )}
        </div>
      )}
      {structureLocked && (
        <div className="db-structure-status" role="status">
          <LockKeyhole size={16} aria-hidden />
          <strong>{label('DB 구조 잠김', 'Database structure locked')}</strong>
          <span>
            {view.canEdit
              ? label(
                  '속성 추가·이름 변경·순서 변경·삭제가 제한됩니다. 행은 편집할 수 있습니다.',
                  'Properties cannot be added, renamed, reordered or deleted. Rows remain editable.',
                )
              : label(
                  '속성 변경이 제한되며 현재 페이지는 읽기 전용입니다.',
                  'Property changes are restricted. This page is read-only.',
                )}
          </span>
        </div>
      )}
      {!current ? null : view.checkingColumns ? (
        <div className="db-structure-status" role="status">
          {label('표 접근 권한을 확인하고 있습니다.', 'Checking table access.')}
        </div>
      ) : current.rowId ? (
        <>
          {order && <div className="db-heading">{order}</div>}
          <dl>
            {properties.map((prop) => (
              <div key={prop.id} tabIndex={-1} id={'doc-property-' + prop.id} className="doc-property">
                <dt>{header(prop)}
                  <ThreadButton property={prop} row={threadRow(view,current,source)} documentId={documentId}
                    pageId={current.id} title={current.title} sessionId={view.sessionId} />
                </dt>
                <dd>{cell(current, prop)}</dd>
              </div>
            ))}
          </dl>
          {source && <TaskLinks key={accessSeq} documentId={documentId} row={current} rows={rows}
            source={source} view={view} ready={ready} />}
        </>
      ) : (
        <>
          <div className="db-heading db-actions" data-expanded={expanded}
            onKeyDown={event => {
              if (event.key !== 'Escape' || event.defaultPrevented || event.nativeEvent.isComposing ||
                  !expanded || !more.current?.offsetWidth || !event.currentTarget.contains(event.target as Node)) return;
              event.preventDefault();
              expand(false);
              more.current.focus();
            }}>
            <span>
              <Database aria-hidden size={16} />
              {embedded ? (
                <a data-page-link="" href={'/docs/' + documentId + '/pages/' + current.id}>
                  {current.title} <ArrowUpRight aria-hidden size={15} />
                </a>
              ) : current.inline ? label('인라인 데이터베이스', 'Inline database') : label('데이터베이스', 'Database')}
              {embedded && !sourceActive(current, parent.pages) && (
                <LockKeyhole size={15} aria-label={label('잠김', 'Locked')} />
              )}
            </span>
            <button type="button" ref={more} className="db-more" aria-expanded={expanded}
              aria-label={label('데이터베이스 도구 더보기', 'More database tools')}
              title={label('데이터베이스 도구 더보기', 'More database tools')}
              onClick={() => expand(!expanded)}>
              <Ellipsis size={20} aria-hidden />
            </button>
            {view.canEdit && !restricted && !structureLocked && <>
              <button className="drive-btn" disabled={!ready} onClick={() => showAutomation(view.headSeq)}>
                <Workflow size={16} aria-hidden />{label('자동화', 'Automations')}
              </button>
              {automation !== undefined && <Suspense>
                <Automations source={current} view={view} ready={ready} seq={automation} close={() => showAutomation(undefined)} />
              </Suspense>}
            </>}
            {(view.canEdit && !restricted && !structureLocked || !!current.rowTemplates?.length) && <>
              <button className="drive-btn" disabled={!ready} onClick={() => showTemplates(view.headSeq)}>
                <FileText size={16} aria-hidden />{label('행 템플릿', 'Row templates')}
              </button>
              {templates !== undefined && <Suspense>
                <RowTemplates source={current} view={view} ready={ready} seq={templates} documentId={documentId}
                  close={() => showTemplates(undefined)} />
              </Suspense>}
            </>}
            <div className="db-add-row" ref={embedded ? undefined : rowSlot}>
              {embedded && view.canEdit && current.sourceId && (
                <InlineRow sourceId={current.sourceId} view={view} ready={ready} />
              )}
            </div>
            {view.isOwner && view.canEdit && !structureLocked && current.sourceId && current.titlePropertyId && (
              <FormBuilder key={current.sourceId} source={current} sessionId={view.sessionId} ready={ready}
                path={'/docs/documents/' + documentId + '/forms/' + current.sourceId} />
            )}
            {canManage && current.sourceId && (
              <DatabaseDisplay source={current} view={view} ready={ready} />
            )}
            {!embedded && view.canEdit && view.isOwner && source?.sourceId && rows.length > 0 && (
              <DatabaseAccess
                rows
                documentId={documentId}
                pageId={source.id}
                sourceId={source.sourceId}
                targets={rows.map((row, i) => ({ id: row.rowId!, name: (i + 1) + ' · ' + row.title }))}
                view={view}
                ready={ready}
              />
            )}
            {!embedded && view.canEdit && view.isOwner && source?.sourceId && properties.length > 0 && (
              <DatabaseAccess
                documentId={documentId}
                pageId={source.id}
                sourceId={source.sourceId}
                targets={properties}
                view={view}
                ready={ready}
              />
            )}
            {!embedded && view.canEdit && view.isOwner && source?.sourceId && (
              <StructureAccess
                sourceId={source.sourceId}
                editable={sharedEditable}
                view={view}
                ready={ready}
              />
            )}
            {!embedded && view.canEdit && !restricted && source?.sourceId && (
              <StructureLock
                sourceId={source.sourceId}
                locked={structureLocked}
                view={view}
                ready={ready}
              />
            )}
            {canManage && (
              <div className="db-property-actions">
                {order}
                <button
                  className="drive-btn"
                  disabled={!ready}
                  onClick={() => open({ mode: 'create' })}
                >
                  <Plus size={16} aria-hidden />
                  {label('속성 추가', 'Add property')}
                </button>
              </div>
            )}
          </div>
          <Sprints key={current.id + ':' + accessSeq} documentId={documentId}
            source={current} rows={rows} view={view} ready={ready} />
          <TableViews key={current.sourceId + ':' + accessSeq} source={current}
            rows={rows} view={view} ready={ready} canShare={canShare}>
            {(visibleRows, result, settings) => {
              const { groups, overall, highlights } = result;
              if (settings.kind === 'map') {
                const basis = properties.find(p => p.id === settings.locationBy && (p.kind === 'location' || p.kind === 'place'));
                return basis && <Suspense fallback={<p role="status">{label('지도를 여는 중…', 'Opening map…')}</p>}>
                  <MapView key={basis.id} {...result} documentId={documentId} source={current} basis={basis} view={view}
                    ready={ready} edit={(rowId, coordinates) => open({ mode: 'cell', propertyId: basis.id, rowId, coordinates })} />
                </Suspense>;
              }
              const date = properties.find(p => p.id === settings.dateBy && (p.kind === 'date' || p.kind === 'dateRange'));
              const schedule = settings.kind === 'calendar' || settings.kind === 'timeline';
              if (schedule && date) return <ScheduleViews key={date.id} {...result} documentId={documentId}
                source={current} basis={date} timeline={settings.kind === 'timeline'} view={view} ready={ready}
                edit={rowId => open({ mode: 'cell', propertyId: date.id, rowId })} />;
              if (settings.kind !== 'table') return <CardViews key={settings.kind + ':' + settings.groupBy}
                {...result} documentId={documentId} source={current} settings={schedule ? { ...settings, kind: 'list' } : settings}
                view={view} ready={ready} cell={cell} empty={visibleRows.length === 0} />;
              return (
              <TableViewport>
                <table
                  className="doc-database"
                  aria-label={embedded ? current.title : label('데이터베이스', 'Database')}
                  style={{ minWidth: `var(--db-table-min, calc(var(--db-title-width, 184px) + ${160 * properties.length}px))` }}
                >
                  <thead>
                    <tr>
                      <th scope="col">
                        <Type aria-hidden size={16} />
                        {label('제목', 'Title')}
                      </th>
                      {properties.map((prop) => (
                        <th key={prop.id} scope="col" data-primary={prop === primary}>
                          {canManage && !embedded ? (
                            <button
                              disabled={!ready}
                              onClick={() => open({ mode: 'manage', propertyId: prop.id })}
                            >
                              {header(prop)}
                            </button>
                          ) : (
                            header(prop)
                          )}
                        </th>
                      ))}
                    </tr>
                  </thead>
                  {!visibleRows.length && (
                    <tbody>
                      <tr>
                        <td colSpan={1 + properties.length}>
                          <p>
                            {rows.length ? label('조건에 맞는 행이 없습니다.', 'No matching rows.') : view.canEdit
                              ? label(
                                  '위의 행 추가를 눌러 첫 페이지를 만드세요.',
                                  'Select Add row above to create the first page.',
                                )
                              : label('아직 행이 없습니다.', 'No rows yet.')}
                          </p>
                        </td>
                      </tr>
                    </tbody>
                  )}
                  {groups.map(group => <tbody key={group.key}>
                    {group.summary && <TableSummary summary={group.summary} columns={1 + properties.length} />}
                    {group.rows.map(row => {
                      const highlight = highlights.get(row.id);
                      return (
                        <tr key={row.rowId} data-tone={highlight?.color}>
                          <td className="db-row-title">
                            <a data-page-link="" href={'/docs/' + documentId + '/pages/' + row.id}>
                              <FileText size={17} aria-hidden />
                              <span>{row.title}</span>
                              {row.rowReadOnly && <small>{label('읽기 전용', 'Read only')}</small>}
                              {row.state === 'locked' && (
                                <LockKeyhole size={15} aria-label={label('잠김', 'Locked')} />
                              )}
                            </a>
                            {highlight && <ColorMark highlight={highlight} />}
                          </td>
                          {properties.map((prop) => (
                            <td key={prop.id} data-primary={prop === primary}>{cell(row, prop)}</td>
                          ))}
                        </tr>
                      );
                    })}
                  </tbody>)}
                  {overall && <tfoot><TableSummary summary={overall} columns={1 + properties.length} total /></tfoot>}
                </table>
              </TableViewport>
              );
            }}
          </TableViews>
        </>
      )}
      {target?.mode === 'cell' && target.file ? (
        <FileDialog
          view={view}
          sourceId={source?.sourceId}
          row={rows.find((r) => r.rowId === target.rowId)}
          property={properties.find((p) => p.id === target.propertyId)}
          ready={ready}
          close={() => open(undefined)}
        />
      ) : target && (
        <PropertyDialog
          target={target}
          restricted={restricted}
          structureLocked={structureLocked}
          view={view}
          sourceId={source?.sourceId}
          properties={properties}
          rows={rows}
          ready={ready}
          close={() => open(undefined)}
        />
      )}
    </div>
  );
}
