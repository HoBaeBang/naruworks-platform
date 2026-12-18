import { useEffect, useState, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { Link } from 'react-router-dom';
import { ChevronRight, Database, FileText, Rows3 } from 'lucide-react';
import { ApiError, get } from '../api';
import type { Item, Scope } from './model';

type Page = {
  id: string;
  parentId: string | null;
  title: string;
  kind: 'page' | 'row' | 'database';
};
type Outline = {
  fileId: string;
  folderId: string | null;
  sessionId: string;
  revision: string;
  pages: Page[];
};
type Result = Page[] | 'loading' | 'files.pagesDenied' | 'files.pagesFailed';

export function Toggle({
  title,
  expanded,
  toggle,
}: {
  title: string;
  expanded: boolean;
  toggle: () => void;
}) {
  const { t } = useTranslation();
  return (
    <button
      type="button"
      className="drive-expand"
      aria-expanded={expanded}
      aria-label={t(expanded ? 'files.collapse' : 'files.expand', { name: title })}
      onClick={(event) => {
        event.stopPropagation();
        toggle();
      }}
    >
      <ChevronRight size={17} aria-hidden />
    </button>
  );
}

export function DocumentTree({
  documentId,
  item,
  scope,
}: {
  documentId: string;
  item: Item;
  scope: Scope;
}) {
  const { t } = useTranslation();
  const { id, parentId } = item;
  const { sessionId, expire } = scope;
  const [result, display] = useState<Result>('loading');
  const [expanded, expand] = useState(new Set<string>());
  const [attempt, retry] = useState(0);
  useEffect(() => {
    const path = '/docs/documents/' + documentId + '/outline';
    let controller: AbortController;
    let timer: number;
    function stop() {
      clearTimeout(timer);
      controller?.abort();
    }
    async function refresh(cancel: AbortSignal, revision?: string) {
      const signal = AbortSignal.any([cancel, AbortSignal.timeout(5000)]);
      async function load(check: boolean) {
        const data = await get<Outline>(path + (check ? '?check=true' : ''), signal);
        signal.throwIfAborted();
        if (data.sessionId !== sessionId) throw new ApiError(401, 'SESSION_CHANGED');
        if (data.fileId !== id || data.folderId !== parentId) throw new ApiError(404, 'MOVED');
        return data;
      }
      try {
        if (revision && (await load(true)).revision !== revision) {
          display('loading');
          revision = undefined;
        }
        if (!revision) {
          // 늦게 도착한 제목을 표시하기 전 현재 세션·위치·권한 및 순번을 다시 확인한다.
          const outline = await load(false);
          revision = (await load(true)).revision;
          if (outline.revision !== revision) {
            timer = window.setTimeout(() => refresh(cancel), 250);
            return;
          }
          // 갱신 사이에는 ID만 유지하고, 새 목록에서 보이지 않는 가지는 잊는다.
          const parents = new Set(outline.pages.map((page) => page.parentId));
          expand((previous) => new Set([...previous].filter((id) => parents.has(id))));
          display(outline.pages);
        }
        timer = window.setTimeout(() => refresh(cancel, revision), 4000);
      } catch (error) {
        if (cancel.aborted) return;
        if (error instanceof ApiError && [401, 403, 404].includes(error.status)) {
          expand(new Set());
          if (error.status === 401) expire();
        }
        display(
          error instanceof ApiError && [401, 403, 404].includes(error.status)
            ? 'files.pagesDenied'
            : 'files.pagesFailed',
        );
      }
    }
    function resume() {
      stop();
      display('loading');
      if (!document.hidden) {
        controller = new AbortController();
        timer = window.setTimeout(() => refresh(controller.signal), 0);
      }
    }
    resume();
    window.addEventListener('focus', resume);
    window.addEventListener('pagehide', stop);
    window.addEventListener('pageshow', resume);
    document.addEventListener('visibilitychange', resume);
    return () => {
      stop();
      window.removeEventListener('focus', resume);
      window.removeEventListener('pagehide', stop);
      window.removeEventListener('pageshow', resume);
      document.removeEventListener('visibilitychange', resume);
    };
  }, [id, parentId, sessionId, expire, documentId, attempt]);

  if (!Array.isArray(result) || !result.length) {
    return (
      <div className="drive-pages-status" role="status">
        {t(Array.isArray(result) ? 'files.noPages' : result)}
        {result === 'files.pagesFailed' && (
          <button onClick={() => retry(attempt + 1)}>{t('retry')}</button>
        )}
      </div>
    );
  }
  const children = new Map<string | null, Page[]>();
  for (const page of result) {
    if (!children.has(page.parentId)) children.set(page.parentId, []);
    children.get(page.parentId)!.push(page);
  }
  function branch(page: Page, depth: number): ReactNode {
    const open = expanded.has(page.id);
    const toggle = () => {
      const next = new Set(expanded);
      if (open) next.delete(page.id);
      else next.add(page.id);
      expand(next);
    };
    const Icon = icons[page.kind];
    const nested = children.get(page.id);
    return (
      <li key={page.id}>
        <div style={{ paddingInlineStart: Math.min(depth, 6) * 14 }}>
          {nested ? <Toggle title={page.title} expanded={open} toggle={toggle} /> : <span />}
          <Link to={'/docs/' + documentId + '/pages/' + page.id}>
            <Icon size={17} aria-hidden />
            <span>{page.title}</span>
            <span>{t(page.kind === 'page' ? 'files.subpage' : 'files.' + page.kind)}</span>
          </Link>
        </div>
        {nested && open && <ul>{nested.map((child) => branch(child, depth + 1))}</ul>}
      </li>
    );
  }
  return (
    <ul className="drive-pages" aria-label={item.name}>
      {children.get(null)?.map((page) => branch(page, 0))}
    </ul>
  );
}

const icons = { page: FileText, row: Rows3, database: Database };
