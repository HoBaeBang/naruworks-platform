import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { ChevronRight, FileText, FolderInput, PanelLeft, Pencil, Plus } from 'lucide-react';
import { Modal } from '../Common';
import { PageActions } from './PageActions';
import type { Page, PageControls } from './editor';
import './pages.css';

type Task = 'create' | 'rename' | 'move';
type Props = {
  documentId: string;
  title: string;
  pageId?: string;
  view: PageControls;
  ready: boolean;
  clearWarning: () => void;
};

export function PageTree({ documentId, title, pageId, view, ready, clearWarning }: Props) {
  const { i18n, t } = useTranslation();
  const label = (ko: string, en: string) => (i18n.language === 'en' ? en : ko);
  const [open, toggle] = useState(() => !window.matchMedia('(max-width: 900px)').matches);
  const [closed, fold] = useState(new Set<string>());
  const [task, start] = useState<{ kind: Task; seq: number }>();
  const [name, setName] = useState('');
  const [parent, setParent] = useState('');
  const [position, setPosition] = useState(0);
  const [failed, fail] = useState(false);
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
  const path = [current];
  while (path[0] !== root) path.unshift(index.get(path[0].parentId ?? root.id)!);
  const href = (page: Page) => '/docs/' + documentId + (page === root ? '' : '/pages/' + page.id);
  const actions = {
    create: label('하위 페이지 만들기', 'Add subpage'),
    rename: label('제목 변경', 'Rename page'),
    move: label('페이지 이동', 'Move page'),
  };
  function begin(kind: Task) {
    clearWarning();
    fail(false);
    start({ kind, seq: view.headSeq });
    setName(kind === 'rename' ? current.title : '');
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
    if (page === current || page.state === 'locked') return;
    destinations.push({ page, depth });
    children.get(page.id)?.forEach((child) => collect(child, depth + 1));
  }
  if (task?.kind === 'move') collect(root, 0);
  return (
    <>
      {open && (
        <nav className="doc-tree" aria-label={tree}>
          <strong>{label('페이지', 'Pages')}</strong>
          <ul>{row(root, 0)}</ul>
        </nav>
      )}
      <div className="doc-path">
        <button aria-label={tree} title={tree} aria-expanded={open} onClick={() => toggle(!open)}>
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
                <button
                  title={actions.rename}
                  aria-label={actions.rename}
                  disabled={!ready}
                  onClick={() => begin('rename')}
                >
                  <Pencil size={15} />
                </button>
                <button
                  title={actions.move}
                  aria-label={actions.move}
                  disabled={!ready}
                  onClick={() => begin('move')}
                >
                  <FolderInput size={16} />
                </button>
              </>
            )}
            <button disabled={!ready} onClick={() => begin('create')}>
              <Plus size={16} />
              {actions.create}
            </button>
          </div>
        )}
      </div>
      {task && (
        <Modal title={actions[task.kind]} close={() => start(undefined)}>
          <form
            className="page-form"
            onSubmit={(event) => {
              event.preventDefault();
              if (
                task.seq !== view.headSeq ||
                !view.run(
                  task.kind === 'move'
                    ? { action: 'movePage', parentId: parent === root.id ? null : parent, position }
                    : task.kind === 'create'
                      ? { action: 'createPage', title: name.trim(), id: crypto.randomUUID() }
                      : { action: 'renamePage', title: name.trim() },
                )
              ) {
                fail(true);
                return;
              }
              if (task.kind === 'create') {
                const next = new Set(closed);
                path.forEach((p) => next.delete(p.id));
                fold(next);
                toggle(true);
              }
              if (task.kind === 'move') fold(new Set());
              start(undefined);
            }}
          >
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
                {label('페이지 제목', 'Page title')}
                <input
                  autoFocus
                  required
                  maxLength={200}
                  value={name}
                  onChange={(e) => setName(e.target.value)}
                />
              </label>
            )}
            {failed && (
              <p role="alert">
                {label(
                  '문서가 변경되었거나 저장 중입니다. 닫고 다시 시도해 주세요.',
                  'This document changed or is saving. Close and try again.',
                )}
              </p>
            )}
            <div className="drive-controls">
              <button type="button" className="drive-btn" onClick={() => start(undefined)}>
                {t('files.cancel')}
              </button>
              <button
                className="drive-btn primary"
                disabled={!ready || (task.kind !== 'move' && !name.trim())}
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
