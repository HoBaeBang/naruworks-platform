import { useLayoutEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { useTreeNavigation } from './treeNavigation';
import { useTranslation } from 'react-i18next';
import { Bell, ChevronRight, Copy, Database, FileText, FolderInput, PanelLeft, Pencil, Plus, Search, X } from 'lucide-react';
import { Modal } from '../Common';
import { Notifications } from './Notifications';
import { MyTasks } from './Sprints';
import { PageFilter } from './PageFilter';
import { DocumentSearch } from './DocumentSearch';
import { MobileInput } from './MobileInput';
import type { HistoryControls } from './history';
import { PageActions } from './PageActions';
import type { Page, PageControls } from './editor';
import './pages.css';

function MobileNavigation({ navigation, inbox, newDocument, search }: {
  search: () => void;
  navigation: ReturnType<typeof useTreeNavigation>;
  inbox: () => void;
  newDocument: () => void;
}) {
  const { i18n } = useTranslation();
  const label = (ko: string, en: string) => i18n.language === 'en' ? en : ko;
  const bar = useRef<HTMLElement>(null);
  useLayoutEffect(() => {
    const node = bar.current!;
    const trigger = navigation.trigger;
    const workspace = node.closest('.doc-workspace');
    // 큰 글자와 안전 영역까지 포함한 실제 높이를 예약한다. 입력 중 숨겨도 문서가 튀지 않는다.
    const observer = new ResizeObserver(() => {
      const height = Math.ceil(node.getBoundingClientRect().height);
      // 스크롤 위치가 정수로 반올림되어도 푸터 하단과 테두리가 겹치지 않도록 한다.
      if (height) document.documentElement.style.setProperty('--doc-nav-inset', height + 2 + 'px');
    });
    observer.observe(node);
    const selection = () => {
      const range = window.getSelection();
      node.hidden = Boolean(range && !range.isCollapsed && workspace?.contains(range.anchorNode));
    };
    selection();
    document.addEventListener('selectionchange', selection);
    return () => {
      observer.disconnect();
      document.documentElement.style.removeProperty('--doc-nav-inset');
      document.removeEventListener('selectionchange', selection);
      // 알림·생성 창에서 펼쳤다면 사라진 하단 버튼 대신 상단 트리로 돌아간다.
      const modal = document.activeElement?.closest('dialog:modal');
      if (modal && !modal.classList.contains('tree-overlay'))
        modal.addEventListener('close', () => {
          if (document.activeElement === document.body && !document.querySelector('dialog:modal'))
            trigger.current?.focus({ preventScroll: true });
        }, { once: true });
    };
  }, [navigation.trigger]);
  return (
    <nav ref={bar} className="doc-mobile-nav" aria-label={label('문서 탐색', 'Document navigation')}>
      <button type="button" aria-haspopup="dialog" onClick={e => navigation.fromBar(e.currentTarget, false)}>
        <FileText size={20} aria-hidden />{label('문서', 'Docs')}
      </button>
      <button type="button" aria-haspopup="dialog" onClick={e => { search(); navigation.fromBar(e.currentTarget, true); }}>
        <Search size={20} aria-hidden />{label('검색', 'Search')}
      </button>
      <button type="button" aria-haspopup="dialog" onClick={inbox}>
        <Bell size={20} aria-hidden />{label('알림', 'Notifications')}
      </button>
      <button type="button" aria-haspopup="dialog" onClick={newDocument}>
        <Plus size={20} aria-hidden />{label('새 문서', 'New doc')}
      </button>
    </nav>
  );
}

type Task = 'create' | 'database' | 'row' | 'duplicate' | 'rename' | 'move';
type Props = {
  loading: boolean;
  rowSlot: HTMLDivElement | null;
  mobileHistory?: HistoryControls;
  newDocument: () => void;
  pendingNavigation: boolean;
  linked?: boolean;
  documentId: string;
  title: string;
  pageId?: string;
  view: PageControls;
  ready: boolean;
  clearWarning: () => void;
};

export function PageTree({ loading, rowSlot, mobileHistory, newDocument, pendingNavigation, linked, documentId, title, pageId, view, ready, clearWarning }: Props) {
  const { i18n, t } = useTranslation();
  const label = (ko: string, en: string) => (i18n.language === 'en' ? en : ko);
  const openInbox = useRef<() => void>(null);
  const [mode, setMode] = useState('title');
  const [closed, fold] = useState(new Set<string>());
  const [task, start] = useState<{ kind: Task; seq: number }>();
  const [copyId, setCopyId] = useState<string>();
  const [inline, setInline] = useState(false);
  const [includeData, setIncludeData] = useState<boolean>();
  const [name, setName] = useState('');
  const [parent, setParent] = useState('');
  const [position, setPosition] = useState(0);
  const [failed, fail] = useState(false);
  const [saving, pending] = useState(false);
  const root: Page = { state: 'active', id: documentId, title, parentId: null, position: 0 };
  const index = new Map<string, Page>([[root.id, root]]);
  const children = new Map<string, Page[]>();
  for (const page of view.pages) {
    index.set(page.id, page);
    const key = page.parentId ?? root.id;
    if (!children.has(key)) children.set(key, []);
    children.get(key)!.push(page);
  }
  const selected = index.get(pageId ?? root.id);
  const navigation = useTreeNavigation(Boolean(selected), pageId);
  useLayoutEffect(() => {
    start(undefined);
    setCopyId(undefined);
    setName('');
    pending(false);
  }, [pageId]);
  if (!selected) {
    return (
      <div className="doc-path page-inactive">
        <span role="status">
          {view.pageState === 'trashed'
            ? label('휴지통에 있는 페이지입니다.', 'This page is in the trash.')
            : label('보관된 페이지입니다.', 'This page is archived.')}
        </span>
        <a data-page-link="" href={'/docs/' + documentId}>
          {label('문서 첫 페이지로 이동', 'Open document home')}
        </a>
      </div>
    );
  }
  const current = selected;
  const database = Boolean(current.titlePropertyId);
  // 페이지 목록에서 부모가 자식보다 먼저 나오므로 역순으로 DB가 속한 가지를 표시한다.
  const branches = new Set<string>();
  for (const page of [...view.pages].reverse()) {
    if (page.titlePropertyId || branches.has(page.id)) {
      branches.add(page.id);
      if (page.parentId) branches.add(page.parentId);
    }
  }
  const copyDatabase = task?.kind === 'duplicate' && branches.has(current.id);
  const nameRestricted = !view.isOwner && (current.sharedStructureEditable === false || current.columnsLimited || current.rowsLimited);
  const restricted =
    (current.protectedBranch && (task?.kind === 'move' || task?.kind === 'duplicate')) ||
    (nameRestricted && task?.kind === 'rename');
  if (task && view.rowSeq > task.seq && (restricted ||
      (task.kind === 'move' && (!index.has(parent) || index.get(parent)?.rowReadOnly)))) {
    start(undefined);
    setName('');
    setParent('');
  }
  const keepDraft = database || task?.kind === 'database' || copyDatabase || (current.rowId && task?.kind === 'rename');
  const copy = copyId ? index.get(copyId) : undefined;
  const path = [current];
  while (path[0] !== root) path.unshift(index.get(path[0].parentId ?? root.id)!);
  const href = (page: Page) => '/docs/' + documentId + (page === root ? '' : '/pages/' + page.id);
  const actions = {
    database: label('데이터베이스 만들기', 'Create database'),
    row: label('행 추가', 'Add row'),
    create: label('하위 페이지 만들기', 'Add subpage'),
    duplicate: label('페이지 복제', 'Duplicate page'),
    rename: label('제목 변경', 'Rename page'),
    move: label('페이지 이동', 'Move page'),
  };
  function begin(kind: Task) {
    clearWarning();
    fail(false);
    setInline(false);
    start({ kind, seq: view.headSeq });
    if (kind === 'duplicate') {
      setIncludeData(undefined);
      const suffix = label(' (사본)', ' (copy)');
      setName(
        Array.from(current.title)
          .slice(0, 200 - suffix.length)
          .join('')
          .trimEnd() + suffix,
      );
    } else setName(kind === 'rename' ? current.title : '');
    setParent(current.parentId ?? root.id);
    setPosition(children.get(current.parentId ?? root.id)?.indexOf(current) ?? 0);
  }
  function row(page: Page, depth: number): React.ReactNode {
    const nested = children.get(page.id);
    const expanded = !closed.has(page.id);
    return (
      <li key={page.id}>
        <div style={{ paddingInlineStart: Math.min(depth, 7) * 12 }}>
          {nested ? (
            <button
              type="button"
              aria-label={
                page.title +
                ' ' +
                (expanded ? label('접기', 'Collapse') : label('펼치기', 'Expand'))
              }
              aria-expanded={expanded}
              onClick={() => {
                const next = new Set(closed);
                if (expanded) next.add(page.id);
                else next.delete(page.id);
                fold(next);
              }}
            >
              <ChevronRight size={15} />
            </button>
          ) : page.titlePropertyId ? (
            <Database size={15} aria-hidden />
          ) : (
            <FileText size={15} aria-hidden />
          )}
          <a
            data-page-link=""
            href={href(page)}
            title={page.title}
            aria-current={current === page ? 'page' : undefined}
          >
            {page.title}
          </a>
        </div>
        {expanded && nested && <ul>{nested.map((p) => row(p, depth + 1))}</ul>}
      </li>
    );
  }
  const tree = label('페이지 트리', 'Page tree');
  const siblings = (children.get(parent) ?? []).filter((page) => page !== current);
  // 현재 페이지와 그 아래 가지는 이동할 부모로 선택할 수 없다.
  const destinations: { page: Page; depth: number }[] = [];
  function collect(page: Page, depth: number) {
    if (page === current || page.rowReadOnly || page.state === 'locked') return;
    if (!page.titlePropertyId) destinations.push({ page, depth });
    children.get(page.id)?.forEach((child) => collect(child, depth + 1));
  }
  if (task?.kind === 'move') collect(root, 0);
  // 전체 페이지에서도 같은 행 추가 버튼과 기존 입력·승인 절차를 사용한다.
  const addRow = database && !linked && !view.checkingColumns && (
    <button className={!navigation.wide ? 'drive-btn' : undefined} disabled={!ready} onClick={() => begin('row')}>
      <Plus size={16} aria-hidden />{actions.row}
    </button>
  );
  return (
    <>
      {!navigation.wide && !view.checkingColumns && (
        <MobileNavigation
          navigation={navigation}
          inbox={() => openInbox.current?.()}
          newDocument={newDocument}
          search={() => { if (mode === 'backlinks') setMode('title'); }}
        />
      )}
      {!navigation.wide && !view.checkingColumns && view.canEdit && mobileHistory && (
        <MobileInput input={view.input} undo={mobileHistory.undo} />
      )}
      <div ref={navigation.dock} className="tree-dock" data-pinned={navigation.wide && navigation.open} />
      <dialog
        ref={navigation.dialog}
        aria-label={tree}
        className="tree-overlay"
        onCancel={(event) => {
          event.preventDefault();
          navigation.close();
        }}
        onClick={(event) => {
          if (event.target === event.currentTarget) navigation.close();
        }}
      />
      {createPortal(
        <nav
          id="page-tree"
          className="doc-tree"
          aria-label={tree}
          onClick={(event) => {
            if (!event.ctrlKey && !event.metaKey && !event.altKey && !event.shiftKey &&
                event.target instanceof Element && event.target.closest('a[aria-current=page]'))
              navigation.close();
          }}
        >
          <div className="tree-heading">
            <strong>{label('페이지', 'Pages')}</strong>
            <button type="button" aria-label={label('페이지 트리 닫기', 'Close page tree')} onClick={navigation.close}>
              <X size={20} aria-hidden />
            </button>
          </div>
          {!navigation.wide && pendingNavigation && (
            <p role="alert">{label('변경 사항을 저장한 뒤 페이지를 이동해 주세요.', 'Save your changes before navigating.')}</p>
          )}
          {!view.checkingColumns && <MyTasks pageId={pageId} key={Math.max(view.rowSeq, view.columnSeq)}
            documentId={documentId} pages={view.pages} />}
          {!view.checkingColumns && <Notifications shortcut={openInbox} visible={navigation.open} key={[documentId, view.sessionId, view.rowSeq, view.columnSeq].join('-')}
            documentId={documentId} pageId={pageId} rootTitle={title} view={view} ready={ready} />}
          <div className="search-modes" role="group" aria-label={label('검색 범위', 'Search in')}>
            {[
              ['title', label('제목', 'Titles')],
              ['body', label('본문', 'Body')],
              ['backlinks', label('역링크', 'Backlinks')],
            ].map(([value, name]) => (
              <button key={value} type="button" aria-pressed={mode === value} onClick={() => setMode(value)}>
                {name}
              </button>
            ))}
          </div>
          {mode === 'title' && !navigation.wide && (
            <p className="tree-scope">{label('현재 문서의 하위 제목만 검색합니다.', 'Search subpage titles in this document only.')}</p>
          )}
          {mode !== 'title' ? (
            <DocumentSearch
              key={documentId + view.sessionId + mode}
              documentId={documentId}
              sessionId={view.sessionId}
              revision={[view.headSeq, view.columnSeq, view.rowSeq].join('/')}
              backlinks={mode === 'backlinks'}
              checking={!navigation.open || Boolean(view.checkingColumns) || (!ready && !loading)}
              pageId={pageId}
            />
          ) : (
            <PageFilter
              key={documentId + view.sessionId}
              root={root}
              current={current}
              branches={children}
              href={href}
              checking={Boolean(view.checkingColumns) || (!ready && !loading)}
            >
              <ul>{row(root, 0)}</ul>
            </PageFilter>
          )}
        </nav>, navigation.host,
      )}
      <div className="doc-path">
        <button
          ref={navigation.trigger}
          aria-label={tree}
          title={tree}
          aria-expanded={navigation.open}
          aria-controls={navigation.open ? 'page-tree' : undefined}
          aria-haspopup={navigation.wide ? undefined : 'dialog'}
          onClick={navigation.toggle}
        >
          <PanelLeft size={17} />
        </button>
        <nav aria-label={label('페이지 경로', 'Page path')}>
          {path.map((page, i) => (
            <span key={page.id}>
              {i > 0 && <ChevronRight size={13} aria-hidden />}
              <a
                data-page-link=""
                href={href(page)}
                title={page.title}
                aria-current={current === page ? 'page' : undefined}
              >
                {page.title}
              </a>
            </span>
          ))}
        </nav>
        <PageActions
          key={[pageId, view.rowSeq].join('/')}
          view={view}
          current={current}
          root={!pageId}
          inherited={path.slice(0, -1).some((p) => p.state === 'locked')}
          ready={ready}
          clearWarning={clearWarning}
        />
        {view.canEdit && (
          <div>
            {pageId && (
              <>
                {!nameRestricted && (
                  <button
                    title={actions.rename}
                    aria-label={actions.rename}
                    disabled={!ready}
                    onClick={() => begin('rename')}
                  >
                    <Pencil size={15} />
                  </button>
                )}
                {!current.rowId && !current.protectedBranch && (
                  <button
                    title={actions.duplicate}
                    aria-label={actions.duplicate}
                    disabled={!ready}
                    onClick={() => begin('duplicate')}
                  >
                    <Copy size={16} aria-hidden />
                  </button>
                )}
                {!current.rowId && !current.protectedBranch && (
                  <button
                    title={actions.move}
                    aria-label={actions.move}
                    disabled={!ready}
                    onClick={() => begin('move')}
                  >
                    <FolderInput size={16} />
                  </button>
                )}
              </>
            )}
            {database ? (
              !navigation.wide && rowSlot ? createPortal(addRow, rowSlot) : addRow
            ) : (
              <>
                <button disabled={!ready} onClick={() => begin('create')}>
                  <Plus size={16} />
                  {actions.create}
                </button>
                <button disabled={!ready} onClick={() => begin('database')}>
                  <Database size={16} />
                  {actions.database}
                </button>
              </>
            )}
          </div>
        )}
        {copy && (
          <span role="status" className="page-copy-status">
            {label('페이지를 복제했습니다.', 'Page duplicated.')}
            <a data-page-link="" href={href(copy)} title={copy.title}>
              {label('사본 열기', 'Open copy')}
            </a>
          </span>
        )}
      </div>
      {task && (
        <Modal title={actions[task.kind]} close={() => !saving && start(undefined)}>
          <form
            className="page-form"
            onSubmit={(event) => {
              event.preventDefault();
              const id = crypto.randomUUID();
              if (saving || restricted) return;
              const run: PageControls['run'] = (operation) => {
                if (!keepDraft) return view.run(operation);
                const accepted = view.run(operation, (code) => {
                  pending(false);
                  if (code) fail(true);
                  else start(undefined);
                });
                if (accepted) pending(true);
                return accepted;
              };
              const submit = () => {
                const title = name.trim();
                switch (task.kind) {
                  case 'move':
                    return run({
                      action: 'movePage',
                      parentId: parent === root.id ? null : parent,
                      position,
                    });
                  case 'rename':
                    return run({ action: 'renamePage', title });
                  case 'row':
                    return (
                      current.sourceId &&
                      run({ action: 'createRow', sourceId: current.sourceId, title, id })
                    );
                  case 'database':
                    return run({ action: 'createDatabase', title, id, ...(inline && { inline }) });
                  case 'duplicate':
                    if (copyDatabase && includeData === undefined) return false;
                    return run({
                      action: 'duplicatePage', title, id,
                      ...(copyDatabase && { includeData }),
                    });
                  case 'create':
                    return run({ action: 'createPage', title, id });
                }
              };
              if (task.seq !== view.headSeq || !submit()) {
                fail(true);
                return;
              }
              setCopyId(task.kind === 'duplicate' ? id : undefined);
              if (['create', 'duplicate'].includes(task.kind) || (task.kind === 'database' && !inline)) {
                const next = new Set(closed);
                path.forEach((p) => next.delete(p.id));
                fold(next);
                if (!navigation.open) navigation.toggle();
              }
              if (task.kind === 'move') fold(new Set());
              if (!keepDraft) start(undefined);
            }}
          >
            {task.kind === 'database' && (
              <fieldset className="page-copy-options" disabled={saving}>
                <legend>{label('표시 방식', 'Display')}</legend>
                {[false, true].map((inside) => (
                  <label key={String(inside)}>
                    <input
                      type="radio"
                      name="databaseDisplay"
                      checked={inline === inside}
                      onChange={() => setInline(inside)}
                    />
                    <span>
                      <strong>{inside ? label('인라인', 'Inline') : label('전체 페이지', 'Full page')}</strong>
                      {inside
                        ? label('이 페이지의 본문 끝에서 표를 편집합니다.', 'Edit the table at the end of this page.')
                        : label('별도 페이지에서 표를 편집합니다.', 'Edit the table on its own page.')}
                    </span>
                  </label>
                ))}
              </fieldset>
            )}
            {copyDatabase && (
              <fieldset className="page-copy-options" disabled={saving}>
                <legend>{label('데이터베이스 복제 범위', 'Database copy options')}</legend>
                <p>
                  {label(
                    '이 페이지와 하위 페이지의 모든 DB에서 속성, 순서, 구조 잠금을 유지합니다.',
                    'All databases in this branch keep their properties, order and structure lock.',
                  )}
                </p>
                <p>
                  {label(
                    '복제 범위 안에 두 원본이 모두 포함된 연결만 복사합니다.',
                    'A link is copied only if both databases are included in the copy.',
                  )}
                </p>
                <p>
                  {label(
                    '관계 속성도 두 표가 함께 복제될 때만 유지됩니다. 행 사이의 연결을 복사하려면 데이터 포함을 선택하세요.',
                    'Relations require both tables in the copy. Include data to keep links between rows.',
                  )}
                </p>
                {[true, false].map((include) => (
                  <label key={String(include)}>
                    <input
                      type="radio"
                      name="includeData"
                      required
                      checked={includeData === include}
                      onChange={() => setIncludeData(include)}
                    />
                    <span>
                      <strong>
                        {include ? label('데이터 포함', 'Include data') : label('구조만', 'Structure only')}
                      </strong>
                      {include
                        ? label('행과 값, 본문, 하위 페이지를 함께 복제합니다.', 'Copy rows, values, content and subpages.')
                        : label('행과 그 아래의 모든 내용을 제외합니다.', 'Skip rows and everything under them.')}
                    </span>
                  </label>
                ))}
              </fieldset>
            )}
            {task.kind === 'duplicate' && !copyDatabase && (
              <p>
                {label(
                  '이 페이지와 모든 하위 페이지를 복제해 원본 바로 다음에 둡니다.',
                  'This page and all its subpages will be copied next to the original.',
                )}
              </p>
            )}
            {task.kind === 'move' ? (
              <>
                <label>
                  {label('상위 페이지', 'Parent page')}
                  <select
                    value={parent}
                    onChange={(e) => {
                      setParent(e.target.value);
                      setPosition(
                        (children.get(e.target.value) ?? []).filter((page) => page !== current)
                          .length,
                      );
                    }}
                  >
                    {destinations.map(({ page, depth }) => (
                      <option key={page.id} value={page.id}>
                        {'· '.repeat(Math.min(depth, 10)) + page.title}
                      </option>
                    ))}
                  </select>
                </label>
                <label>
                  {label('순서', 'Position')}
                  <select value={position} onChange={(e) => setPosition(Number(e.target.value))}>
                    <option value="0">{label('맨 처음', 'First')}</option>
                    {siblings.map((p, i) => (
                      <option key={p.id} value={i + 1}>
                        {label(p.title + ' 다음', 'After ' + p.title)}
                      </option>
                    ))}
                  </select>
                </label>
              </>
            ) : (
              <label>
                {task.kind === 'row'
                  ? label('행 제목', 'Row title')
                  : task.kind === 'database'
                    ? label('데이터베이스 이름', 'Database name')
                    : label('페이지 제목', 'Page title')}
                <input
                  autoFocus
                  disabled={saving}
                  required
                  maxLength={200}
                  value={name}
                  onChange={(e) => setName(e.target.value)}
                />
              </label>
            )}
            {keepDraft && !saving && (failed || task.seq !== view.headSeq) ? (
              <>
                <p role="alert">
                  {restricted
                    ? label('구조 편집 권한이 필요합니다. 입력은 유지됩니다.', 'Structure access is required. Your draft is kept.')
                    : label('문서가 변경되었습니다. 입력을 확인해 주세요.', 'The document changed. Review your draft.')}
                </p>
                {!restricted && (
                  <button
                    type="button"
                    className="drive-btn"
                    disabled={!ready}
                    onClick={() => {
                      fail(false);
                      start({ ...task, seq: view.headSeq });
                    }}
                  >
                    {label('최신 내용 확인 후 입력 유지', 'Keep draft after review')}
                  </button>
                )}
              </>
            ) : !keepDraft && failed && (
              <p role="alert">
                {label(
                  '문서가 변경되었거나 저장 중입니다. 닫고 다시 시도해 주세요.',
                  'This document changed or is saving. Close and try again.',
                )}
              </p>
            )}
            <div className="drive-controls">
              <button type="button" className="drive-btn" disabled={saving} onClick={() => start(undefined)}>
                {t('files.cancel')}
              </button>
              <button
                className="drive-btn primary"
                disabled={
                  !ready || saving || restricted ||
                  (keepDraft && (failed || task.seq !== view.headSeq)) ||
                  (task.kind !== 'move' && !name.trim()) ||
                  (copyDatabase && includeData === undefined)
                }
              >
                {actions[task.kind]}
              </button>
            </div>
          </form>
        </Modal>
      )}
    </>
  );
}
