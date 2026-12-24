import { type ReactNode, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { Link, useNavigate } from 'react-router-dom';
import {
  Undo2,
  Redo2,
  Download,
  Folder,
  FolderPlus,
  ChevronRight,
  ArrowRight,
  HardDrive,
  Ellipsis,
  Users,
} from 'lucide-react';
import { ApiError, change, get } from '../api';
import { Feedback, Modal } from '../Common';
import { ReadingLinkButton } from './ReadingLink';
import { ReadershipButton } from './Readership';
import { VersionsButton } from './Versions';
import { Presence } from './Presence';
import { ThreadButton } from './PageThreads';
import { usePageNavigation, useToolSpace } from './usePageNavigation';
import { useDetailPanel } from './useDetailPanel';
import { SuggestionButton } from './TextSuggestions';
import { threadRow } from './threadProperty';
import { Applicant } from './AccessRequests';
import { ShareDialog } from '../drive/ShareDialog';
import { createPortal } from 'react-dom';
import { type Scope, useDriveError, useFolder } from '../drive/model';
import { FolderDialog, More } from '../drive/FolderDialog';
import type { HistoryControls } from './history';
import { Find } from './Find';
import { Presentation } from './Presentation';
import { SourceLinks } from './SourceLinks';
import { DatabaseTable } from './DatabaseTable';
import { Wiki } from './Wiki';
import { PageTree } from './PageTree';
import type { ConflictCopy, LivePerson, PageControls, PresentationView } from './editor';
import { DocsHome, type Home, type HomeDocument } from './DocsHome';
import { Templates, type Template } from './Templates';
import { mountEditor, type Snapshot, type State, type FindControls } from './editor';
import 'prosemirror-view/style/prosemirror.css';
import './docs.css';
import './reader.css';

type Choice = { folderId: string | null; name: string | null };
const storage = '/docs/storage-folder';
const documents = '/docs/documents';
async function save<T>(scope: Scope, path: string, method: string, body: object): Promise<T> {
  const response = await change(scope.sessionId, path, {
    method,
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
  });
  return response.json();
}
function useLabels() {
  const { t, i18n } = useTranslation();
  const label = (ko: string, en: string) => (i18n.language === 'en' ? en : ko);
  return {
    t,
    label,
    english: i18n.language === 'en',
    title: label('문서 제목', 'Document title'),
    location: label('저장 폴더', 'Storage folder'),
    error: label(
      '저장하지 못했습니다. 제목과 폴더를 확인한 뒤 다시 시도해 주세요.',
      'Could not save. Check the title and folder and try again.',
    ),
  };
}

function Folders({
  scope,
  close,
  choose,
  busy,
  guide,
}: {
  scope: Scope;
  close: () => void;
  choose: (id: string | null) => void;
  busy: boolean;
  guide: boolean;
}) {
  const { t, label, location } = useLabels();
  const [target, go] = useState<string | null>(null);
  const [adding, add] = useState(false);
  const { query, crumbs, items } = useFolder(scope, target);
  const folders = items.filter((f) => f.kind === 'folder');
  return (
    <section className="doc-folders">
      <h1>{location}</h1>
      <nav className="drive-path" aria-label={t('files.path')}>
        <button onClick={() => go(null)}>{t('files.my')}</button>
        {crumbs.map((c) => (
          <button key={c.id} onClick={() => go(c.id)}>
            <ChevronRight size={14} />
            {c.name}
          </button>
        ))}
      </nav>
      {query.isPending ? (
        <Feedback text={t('loading')} />
      ) : query.isError && !query.isFetchNextPageError ? (
        <Feedback text={t('files.listError')} retry={() => void query.refetch()} />
      ) : (
        <div className="destinations">
          {folders.map((f) => (
            <button key={f.id} onClick={() => go(f.id)}>
              <Folder size={17} />
              {f.name}
            </button>
          ))}
          {!folders.length && !query.hasNextPage && <p>{t('files.noFolders')}</p>}
          <More query={query} />
        </div>
      )}
      <button className="drive-btn" disabled={busy || !query.isSuccess} onClick={() => add(true)}>
        <FolderPlus size={16} />
        {t('files.create')}
      </button>
      <p>
        {label(
          '변경한 위치는 앞으로 만드는 문서에만 적용됩니다.',
          'Only new documents will use this folder.',
        )}
      </p>
      <div className="drive-controls">
        <button className="drive-btn" disabled={busy} onClick={close}>
          {t('files.cancel')}
        </button>
        <button
          className="drive-btn primary"
          disabled={busy || !query.isSuccess}
          onClick={() => choose(target)}
        >
          {guide
            ? target
              ? label('이 폴더에 만들고 열기', 'Create here and open')
              : label('/naru-docs에 만들고 열기', 'Create in /naru-docs and open')
            : target
              ? label('이 폴더 사용', 'Use this folder')
              : label('/naru-docs 사용', 'Use /naru-docs')}
        </button>
      </div>
      {adding && (
        <FolderDialog
          task={{ action: 'create' }}
          scope={scope}
          parent={target}
          close={() => add(false)}
          done={() => add(false)}
        />
      )}
    </section>
  );
}
type QuickCreate = { close: () => void; canLeave: () => boolean };
function Create({ scope, quick }: { scope: Scope; quick?: QuickCreate }) {
  const { t, label, title, location, error, english } = useLabels();
  const [enteredTitle, setTitle] = useState<string>();
  const [template, selectTemplate] = useState<Template>();
  const name = enteredTitle ?? template?.title ?? '';
  const titleInput = useRef<HTMLInputElement>(null);
  const submitting = useRef(false);
  function chooseTemplate(next?: Template) {
    if (!name.trim()) setTitle(undefined);
    selectTemplate(next);
    create.reset();
    requestAnimationFrame(() => {
      titleInput.current?.focus();
      titleInput.current?.select();
    });
  }
  const [picking, pick] = useState<{ guide: boolean; copyId?: string }>();
  const [copy, setCopy] = useState<string>();
  const home = useQuery({
    enabled: !quick,
    refetchInterval: 10_000,
    refetchOnWindowFocus: 'always',
    queryKey: ['docs-home', scope.sessionId],
    queryFn: ({ signal }) => get<Home>('/docs/home', signal),
    retry: false,
    gcTime: 0,
  });
  const favorite = useMutation({
    mutationFn: (doc: HomeDocument) =>
      save(scope, documents + '/' + doc.id + '/favorite', 'PUT', { favorite: !doc.favorite }),
    onSettled: async () => {
      await home.refetch();
    },
  });
  const navigate = useNavigate();
  const client = useQueryClient();
  const key = ['docs-folder', scope.sessionId];
  const folder = useQuery({
    queryKey: key,
    queryFn: ({ signal }) => get<Choice>(storage, signal),
    retry: false,
    gcTime: 0,
  });
  const update = useMutation({
    mutationFn: (folderId: string | null) => save<Choice>(scope, storage, 'PUT', { folderId }),
    onSuccess: async (data) => {
      await client.cancelQueries({ queryKey: key });
      client.setQueryData(key, data);
      void client.invalidateQueries({ queryKey: ['drive', scope.sessionId] });
      pick(undefined);
    },
  });
  const create = useMutation({
    mutationFn: (guide?: { folderId: string | null; copyId?: string }) =>
      guide
        ? save<{ documentId: string }>(scope, '/docs/getting-started', 'POST', {
            ...guide,
            english,
          })
        : save<{ documentId: string }>(scope, documents, 'POST', {
            title: name.trim(),
            templateId: template?.id,
            folderId: folder.data?.folderId ?? null,
          }),
    onError: (err) => {
      submitting.current = false;
      if (
        err instanceof ApiError &&
        ['DOCS_ALREADY_STARTED', 'DOCUMENT_UNAVAILABLE'].includes(err.code)
      ) {
        pick(undefined);
        if (!quick) void home.refetch();
        void folder.refetch();
      }
    },
    onSuccess: (doc) => {
      void client.invalidateQueries({ queryKey: ['drive', scope.sessionId] });
      if (!quick) navigate('/docs/' + doc.documentId, { replace: true });
    },
  });
  function start(folderId: string | null, copyId?: string) {
    if (submitting.current) return;
    submitting.current = true;
    create.mutate({ folderId, copyId });
  }
  const problem = folder.error || home.error || update.error || create.error || favorite.error;
  useDriveError(problem, scope.expire);
  // 기존 메뉴로 진입하는 사이 서비스가 숨겨졌다면 현재 노출 상태를 다시 확인한다.
  useEffect(() => {
    if (problem instanceof ApiError && problem.code === 'DOCUMENT_UNAVAILABLE')
      void client.invalidateQueries({ queryKey: ['catalog', scope.sessionId] });
  }, [client, problem, scope.sessionId]);
  const display = (content: ReactNode) => quick
    ? createPortal(
        <Modal
          title={label('새 문서', 'New document')}
          close={() => {
            if (!submitting.current && !update.isPending) quick.close();
          }}
        >
          {content}
        </Modal>,
        document.body,
      )
    : content;
  if (
    [folder.error, home.error].some(
      (e) => e instanceof ApiError && e.code === 'DOCUMENT_UNAVAILABLE',
    )
  )
    return display(<Feedback text={t('denied')} />);
  if (folder.isPending || (!quick && home.isPending)) return display(<Feedback text={t('loading')} />);
  if (home.isError)
    return display(<Feedback text={t('files.listError')} retry={() => void home.refetch()} />);
  if (folder.isError)
    return display(<Feedback text={t('files.listError')} retry={() => void folder.refetch()} />);
  return display(
    <div className={quick ? 'doc-start doc-quick' : picking ? 'doc-start' : 'doc-start with-templates'}>
      {!quick && home.data && !picking && (
        <DocsHome
          copy={copy}
          setCopy={setCopy}
          data={home.data}
          folder={folder.data.name ?? '/naru-docs'}
          busy={create.isPending || favorite.isPending}
          start={(copyId) => start(folder.data.folderId, copyId)}
          changeFolder={(copyId) => {
            create.reset();
            pick({ guide: true, copyId });
          }}
          favorite={(doc) => favorite.mutate(doc)}
          resetError={() => create.reset()}
        />
      )}
      {picking ? (
        <Folders
          scope={scope}
          guide={picking.guide}
          choose={(id) => (picking.guide ? start(id, picking.copyId) : update.mutate(id))}
          busy={update.isPending || create.isPending}
          close={() => {
            update.reset();
            create.reset();
            pick(undefined);
          }}
        />
      ) : (
        <form
          onSubmit={(e) => {
            e.preventDefault();
            if (!name.trim() || submitting.current || (quick && !quick.canLeave())) return;
            submitting.current = true;
            // 원본 권한이 사라져 창이 닫힌 뒤 도착한 생성 응답은 이동에 사용하지 않는다.
            create.mutate(undefined, quick ? {
              onSuccess: (doc) => navigate('/docs/' + doc.documentId),
            } : undefined);
          }}
        >
          {!quick && <h1>{label('새 문서', 'New document')}</h1>}
          {template && (
            <div className="template-choice">
              <span>{template.title}</span>
              <button type="button" disabled={create.isPending} onClick={() => chooseTemplate()}>
                {label('빈 문서로 변경', 'Switch to blank')}
              </button>
            </div>
          )}
          <label>
            {title}
            <input
              ref={titleInput}
              autoFocus={Boolean(quick)}
              value={name}
              onChange={(e) => setTitle(e.target.value)}
              disabled={create.isPending}
              placeholder={label('제목을 입력하세요', 'Enter a title')}
            />
          </label>
          <div>
            {location}
            <button
              className="doc-location"
              type="button"
              disabled={create.isPending}
              onClick={() => {
                create.reset();
                pick({ guide: false });
              }}
            >
              <Folder size={19} />
              <span>{folder.data.name ?? '/naru-docs'}</span>
              {label('변경', 'Change')}
              <ChevronRight size={16} />
            </button>
          </div>
          <p>
            {folder.data.folderId
              ? label(
                  '새 문서는 이 폴더에 자동으로 저장됩니다.',
                  'New documents are saved in this folder.',
                )
              : label(
                  '내 드라이브에 이 폴더가 없으면 문서를 만들 때 함께 생성합니다.',
                  'This folder will be created in My Drive if needed.',
                )}
          </p>
          <div className="drive-controls">
            {!create.isPending && (quick ? (
              <button className="drive-btn" type="button" onClick={quick.close}>{t('files.cancel')}</button>
            ) : (
              <Link className="drive-btn" to="/">
                {t('files.cancel')}
              </Link>
            ))}
            <button className="drive-btn primary" disabled={!name.trim() || create.isPending || (quick && !quick.canLeave())}>
              {template
                ? label('템플릿으로 만들기', 'Create from template')
                : label('문서 만들기', 'Create document')}
              <ArrowRight size={16} />
            </button>
          </div>
        </form>
      )}
      {!quick && !picking && (
        <Templates
          scope={scope}
          selected={template?.id}
          busy={create.isPending}
          choose={chooseTemplate}
        />
      )}
      {favorite.isError && (
        <p role="alert">
          {label('즐겨찾기를 변경하지 못했습니다.', 'Could not update favorites.')}
        </p>
      )}
      {(create.isError || update.isError) && (
        <p role="alert">
          {create.error instanceof ApiError && create.error.code === 'DOCS_ALREADY_STARTED'
            ? label(
                '이미 시작한 계정입니다. 도움말에서 새 사본을 만들 수 있습니다.',
                'Already started. Create another copy from Help.',
              )
            : error}
        </p>
      )}
    </div>
  );
}

const english: Record<State, string> = {
  '저장 중': 'Saving',
  저장됨: 'Saved',
  '저장 보류': 'Save paused',
  '연결 종료': 'Disconnected',
  '재연결 중': 'Reconnecting',
  '보기 전용': 'Read only',
};
function PackageDownload({
  file,
  title,
  disabled,
}: {
  file: string;
  title: string;
  disabled: boolean;
}) {
  const { label } = useLabels();
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState(false);
  const active = useRef<AbortController | null>(null);
  useEffect(() => () => active.current?.abort(), []);
  async function download() {
    if (busy || disabled) return;
    setBusy(true);
    setProblem(false);
    const controller = new AbortController();
    active.current = controller;
    try {
      const response = await fetch(
        '/api/v1/drive/files/' + encodeURIComponent(file) + '/download',
        { signal: controller.signal, cache: 'no-store' },
      );
      if (!response.ok || response.headers.get('content-type') !== 'application/zip')
        throw new Error();
      const blob = await response.blob();
      if (controller.signal.aborted) return;
      const link = document.createElement('a');
      link.href = URL.createObjectURL(blob);
      link.download = title + '.naru-meta.zip';
      link.click();
      window.setTimeout(() => URL.revokeObjectURL(link.href), 30000);
    } catch {
      if (!controller.signal.aborted) setProblem(true);
    } finally {
      setBusy(false);
    }
  }
  return (
    <div className="package-download">
      <button type="button" disabled={busy || disabled} onClick={download}>
        <Download size={15} />
        {label('복원 ZIP', 'Backup ZIP')}
      </button>
      {problem && (
        <p role="alert">
          {label(
            '최신 복원 파일을 받을 수 없습니다. 잠시 후 다시 시도해 주세요.',
            'Latest backup unavailable. Please try again shortly.',
          )}
        </p>
      )}
    </div>
  );
}
function Editor({ scope, id, pageId }: { scope: Scope; id: string; pageId?: string }) {
  const [expanded, expand] = useState(false);
  const [creating, createDocument] = useState(false);
  const more = useRef<HTMLButtonElement>(null);
  const [sharing, share] = useState(false);
  const [generation, restart] = useState(0);
  const [route, setRoute] = useState(pageId);
  const [loading, setLoading] = useState(true);
  const [tree, setPages] = useState<PageControls>();
  const previousSeq = useRef<number | undefined>(undefined);
  const pages = loading ? undefined : tree;
  const toolSpace = useToolSpace(loading);
  const locationKey = [id, pageId, scope.sessionId, generation].join('/');
  useDetailPanel(locationKey, pages?.columnSeq, pages?.rowSeq);
  const [presence, showPeople] = useState<{ key: string; people: LivePerson[] }>();
  const [remoteSeq, setRemoteSeq] = useState<number>();
  const [warning, warn] = useState<'pending' | 'conflict'>();
  const { t, label, title } = useLabels();
  const root = useRef<HTMLDivElement>(null);
  const [documentInfo, opened] = useState<Pick<Snapshot, 'title' | 'isOwner' | 'driveFileId'>>();
  const doc = loading ? undefined : documentInfo;
  const [draft, set] = useState('');
  const [state, report] = useState<State>();
  const [conflict, setConflict] = useState<ConflictCopy | 'saving'>();
  const dirtyTitle = useRef(false);
  const [history, showHistory] = useState<HistoryControls>();
  const [presentation, showPresentation] = useState<PresentationView>();
  const [find, showFind] = useState<FindControls>();
  const [slot, setSlot] = useState<HTMLDivElement | null>(null);
  const [rowSlot, setRowSlot] = useState<HTMLDivElement | null>(null);
  const client = useQueryClient();
  // 이전 페이지의 편집 권한과 명령은 새 주소에서 한 프레임도 사용하지 않는다.
  const [selected, select] = useState<string | undefined>(() => window.history.state?.dbSource);
  if (route !== pageId) {
    setRoute(pageId);
    setLoading(true);
    report(undefined);
    warn(undefined);
    select(window.history.state?.dbSource);
  }
  useLayoutEffect(() => {
    let active = true;
    if (previousSeq.current !== undefined) window.scrollTo(0, 0);
    dirtyTitle.current = false;
    expand(false);
    createDocument(false);
    share(false);
    setConflict(undefined);
    showHistory(undefined);
    showFind(undefined);
    showPresentation(undefined);
    setRemoteSeq(undefined);
    showPeople(undefined);
    const stop = mountEditor(
      root.current!,
      id,
      scope.sessionId,
      ({ title, isOwner, driveFileId }) => {
        setLoading(false);
        dirtyTitle.current = false;
        opened({ title, isOwner, driveFileId });
        set(title);
      },
      (s) => {
        if (!active) return;
        report(s);
        if (s === '저장됨') warn((w) => (w === 'pending' ? undefined : w));
        if (s === '연결 종료') {
          previousSeq.current = undefined;
          setLoading(false);
          createDocument(false);
          setConflict(undefined);
          share(false);
          expand(false);
          opened(undefined);
          showPresentation(undefined);
          setPages(undefined);
          warn(undefined);
          showFind(undefined);
          set('');
        }
      },
      setRemoteSeq,
      () => dirtyTitle.current,
      (controls) => {
        if (active) showHistory(controls);
      },
      (view) => {
        if (active) showFind(view);
      },
      (view) => {
        if (active) showPresentation(view);
      },
      {
        pageId,
        previousSeq: previousSeq.current,
        update: (view) => {
          if (!active) return;
          previousSeq.current = view.headSeq;
          setPages(view);
        },
        conflict: (copy) => {
          if (active) setConflict(copy);
        },
        presence: (people) => {
          if (active) showPeople(people.length ? { key: locationKey, people } : undefined);
        },
        warn,
        reopen: () => { if (active) restart((n) => n + 1); },
        clearReview: () => {
          if (active) setPages(old => old && { ...old, canComment: false, canSuggest: false });
        },
        redact: (columnSeq, rowSeq, verified) => {
          if (!active) return;
          setPages((old) => old && {
            ...old,
            columnSeq,
            rowSeq,
            checkingColumns: !verified,
            wiki: verified?.wiki,
            inactivePages: verified?.inactivePages ?? [],
            pages: verified?.pages ?? (rowSeq > old.headSeq
              ? []
              : old.pages.map((p) => ({ ...p, properties: [], values: {}, files: {}, views: [], myTask: false, automations: [], rowTemplates: [], sprints: [], sprintId: undefined, taskLinks: [], reactions: [], verifications: {}, buttonRuns: {} }))),
            run: () => false,
          });
        },
      },
    );
    return () => {
      active = false;
      stop();
    };
  }, [id, scope.sessionId, pageId, generation, locationKey]);
  useEffect(() => {
    if (!pages?.checkingColumns) document.body.classList.remove('doc-checking-row');
  }, [pages]);
  const rename = useMutation({
    mutationFn: () =>
      save<{ title: string }>(scope, documents + '/' + id, 'PATCH', {
        title: draft.trim(),
        expectedTitle: doc?.title,
      }),
    onSuccess: (data) => {
      dirtyTitle.current = false;
      opened((current) => current && { ...current, title: data.title });
      set(data.title);
      void client.invalidateQueries({ queryKey: ['drive', scope.sessionId] });
    },
  });
  useDriveError(rename.error, scope.expire);
  const follow = usePageNavigation(id, pages, rename.isPending, warn);
  const inactive = pages?.pageState === 'archived' || pages?.pageState === 'trashed';
  const synced = remoteSeq !== undefined && pages !== undefined && pages.headSeq >= remoteSeq;
  const current = pages?.pages.find((p) => p.id === pageId);
  const database = current?.titlePropertyId;
  const linked = database && selected && current.linkedSourceIds?.includes(selected)
    ? pages?.pages.find((p) => p.titlePropertyId && p.sourceId === selected)
    : undefined;
  // 연결 해제·이동·권한 회수 후 옛 선택으로 다시 전환되지 않게 한다.
  if (selected && pages && !pages.checkingColumns && !linked) select(undefined);
  useEffect(() => {
    if (selected !== window.history.state?.dbSource)
      window.history.replaceState({ ...window.history.state, dbSource: selected }, '');
  }, [selected]);
  const readyForApproval = (seq: number) => Boolean(
    synced && pages?.canEdit && pages.headSeq === seq && !pages.checkingColumns &&
    state === '저장됨' && !rename.isPending && draft === doc?.title &&
    !database && !conflict && presentation?.canStart()
  );
  const canLeave = () => Boolean(
    synced && pages && !pages.checkingColumns && !rename.isPending &&
    (state === '저장됨' || state === '보기 전용') && draft.trim() === doc?.title && pages.canLeave()
  );
  const paper = (
    <section className="doc-paper">
      <div className="doc-tools" ref={toolSpace} data-transition={loading && Boolean(tree)}>
        <Link to="/drive" aria-label={t('files.my')} title={t('files.my')}>
          <HardDrive size={17} />
          <span>{t('files.my')}</span>
        </Link>
        <div className="doc-extra">
          {doc && !database && pages?.canEdit && history && (
            <div
              className="doc-history"
              role="group"
              aria-label={label('본문 편집 이력', 'Document history')}
            >
              <button
                type="button"
                disabled={!history.undo}
                aria-label={label('실행 취소', 'Undo')}
                title={label('실행 취소', 'Undo') + ' (Ctrl/⌘ Z)'}
                onClick={() => history.run('undo')}
              >
                <Undo2 aria-hidden size={17} />
              </button>
              <button
                type="button"
                disabled={!history.redo}
                aria-label={label('다시 실행', 'Redo')}
                title={label('다시 실행', 'Redo') + ' (Ctrl/⌘ Shift Z)'}
                onClick={() => history.run('redo')}
              >
                <Redo2 aria-hidden size={17} />
              </button>
            </div>
          )}
          {doc && !inactive && !database && find && slot && (
            <Find key={id} view={find} slot={slot} ready={state === '저장됨'} />
          )}
          {doc && !inactive && !database && presentation && (
            <Presentation
              key={'presentation-' + (pageId ?? id)}
              view={presentation}
              synced={synced}
              title={current?.title ?? doc.title}
              ready={
                (state === '저장됨' || state === '보기 전용') &&
                !rename.isPending &&
                draft.trim() === doc.title
              }
            />
          )}
          {doc?.isOwner && !inactive && (
            <VersionsButton key={locationKey} documentId={id} scope={scope}
              editor={{
                pageId, title: current?.title ?? doc.title,
                ready: readyForApproval,
              }}
            />
          )}
          {doc?.isOwner && !inactive && (
            <ReadershipButton key={'readership-' + locationKey} documentId={id} scope={scope} />
          )}
          {doc?.isOwner && !pageId && !inactive && (
            <ReadingLinkButton key={'reading-' + locationKey} documentId={id} scope={scope}
              ready={readyForApproval} />
          )}
          {doc?.isOwner && (
            <PackageDownload
              key={doc.title}
              title={doc.title}
              file={doc.driveFileId}
              disabled={draft.trim() !== doc.title || state !== '저장됨'}
            />
          )}
          {doc && pages && !inactive && !pages.checkingColumns && (
            <ThreadButton key={'threads-' + (pageId ?? id)} documentId={id} pageId={pageId}
              row={threadRow(pages, current)}
              view={database ? undefined : find}
              seq={synced && (state === '저장됨' || state === '보기 전용') ? pages.headSeq : undefined}
              selectable={pages.canEdit || pages.canComment}
              title={current?.title ?? doc.title} sessionId={scope.sessionId} />
          )}
          {doc && pages && !inactive && !database && !pages.checkingColumns && (
            <SuggestionButton key={'suggestions-' + (pageId ?? id)} documentId={id} pageId={pageId}
              view={find} seq={synced && (state === '저장됨' || state === '보기 전용') ? pages.headSeq : undefined}
              selectable={pages.canEdit || pages.canSuggest} editor={pages.canEdit}
              title={current?.title ?? doc.title} sessionId={scope.sessionId} />
          )}
          {doc && pages && !inactive && !pages.checkingColumns && (
            <div className="doc-presence-slot">
              {presence?.key === locationKey && <Presence people={presence.people} />}
            </div>
          )}
        </div>
        {documentInfo?.isOwner && (
          <button disabled={loading} className="doc-share" type="button" aria-haspopup="dialog" aria-label={t('share.title')} onClick={() => share(true)}>
            <Users aria-hidden size={16} /><span>{t('share.title')}</span>
          </button>
        )}
        {sharing && doc?.isOwner && createPortal(
          <ShareDialog scope={scope} close={() => share(false)}
            item={{ id: doc.driveFileId, documentId: id, name: doc.title, kind: 'file',
              mimeType: 'application/vnd.naruworks.document' }} />,
          document.body,
        )}
        <output>
          {state === '저장됨' && doc && draft.trim() !== doc.title
            ? label('제목 미저장', 'Unsaved title')
            : state
              ? label(state, english[state])
              : tree ? null : t('loading')}
        </output>
      </div>
      <div className="doc-content" aria-busy={loading}>
        {loading && tree && <p className="doc-page-loading" role="status">{t('loading')}</p>}
        {state === '보기 전용' && pages && !pages.checkingColumns && (pages.canComment || pages.canSuggest) && (
          <div className="doc-review" role="status">
            <strong>{[pages.canComment && label('댓글 허용', 'Comments allowed'),
              pages.canSuggest && label('제안 허용', 'Suggestions allowed')].filter(Boolean).join(' · ')}</strong>
            {pages.canSuggest && !database && label('본문을 선택한 뒤 제안을 열어 보세요.', 'Select text and open Suggestions.')}
          </div>
        )}
        {(state === '연결 종료' || (state === '보기 전용' && pages && !pages.checkingColumns && !pages.canManagePages)) && (
          <Applicant key={id} scope={scope} id={id} viewer={state === '보기 전용'}
            comment={pages?.canComment} suggestion={pages?.canSuggest} />
        )}
        {warning && (
          <p role="alert">
            {warning === 'pending'
              ? label(
                  '변경 사항을 저장한 뒤 페이지를 이동해 주세요.',
                  'Save your changes before navigating.',
                )
              : label(
                  '페이지 변경을 저장하지 못했습니다. 최신 트리와 제목을 확인해 주세요.',
                  'Could not save changes. Check the latest tree and title.',
                )}
          </p>
        )}
        <div className="doc-find-slot" ref={setSlot} />
        {doc && pages?.canEdit && history?.superseded && (
          <p className="history-notice" role="status">
            {history.superseded === 'block'
              ? label(
                  '다른 변경이 먼저 저장되어 블록 변경을 중단했습니다. 최신 내용을 확인해 주세요.',
                  'Another edit was saved first. Review the document before changing the block.',
                )
              : label(
                  '다른 변경이 먼저 저장되어 되돌리기를 중단했습니다. 최신 내용을 확인해 주세요.',
                  'Another edit was saved first. Review the latest document before trying again.',
                )}
          </p>
        )}
        {pageId && pages && !inactive && (
          <h1 className="doc-page-title">
            {current?.title}
            {current?.rowReadOnly && <small>{label('읽기 전용', 'Read only')}</small>}
          </h1>
        )}
        {doc && !pageId && (
          <form
            onSubmit={(e) => {
              e.preventDefault();
              if (doc.isOwner && draft.trim() && draft.trim() !== doc.title && !rename.isPending)
                rename.mutate();
            }}
          >
            <input
              aria-label={title}
              value={draft}
              readOnly={!doc.isOwner || rename.isPending}
              onChange={(e) => {
                dirtyTitle.current = e.target.value.trim() !== doc.title;
                if (!dirtyTitle.current && state === '저장됨' && warning === 'pending')
                  warn(undefined);
                set(e.target.value);
              }}
            />
            {doc.isOwner && draft.trim() !== doc.title && (
              <button className="drive-btn primary" disabled={!draft.trim() || rename.isPending}>
                {label('제목 저장', 'Save title')}
              </button>
            )}
          </form>
        )}
        {doc && pages && !inactive && !pages.checkingColumns && (!pageId || (current && !current.sourceId)) && (
          <Wiki
            key={'wiki-' + (pageId ?? id)}
            view={pages}
            documentId={id}
            title={doc.title}
            current={current}
            ready={synced && (state === '저장됨' || state === '보기 전용') && draft.trim() === doc.title}
          />
        )}
        {doc && rename.isError && (
          <p role="alert">
            {label(
              '제목을 저장하지 못했습니다. 이름이 중복되거나 변경됐는지 확인해 주세요.',
              'Could not save the title. Check for a duplicate or changed name.',
            )}
          </p>
        )}
        {state === '연결 종료' && (
          <p role="alert">
            {label(
              '문서를 열 수 없습니다. 로그인 상태와 접근 권한을 확인해 주세요.',
              'Check your sign-in and access to this document.',
            )}{' '}
            <button onClick={() => window.location.reload()}>{t('retry')}</button>
          </p>
        )}
        {state === '저장 보류' && (
          <p role="alert" className="doc-conflict">
            {conflict === 'saving' ? label(
              '충돌한 문단의 사본을 저장하고 있습니다. 이 탭을 열어 두세요.',
              'Saving a copy of the conflicting paragraph. Keep this tab open.',
            ) : conflict ? (
              <>
                {label(
                  '원본 폴더에 충돌한 문단의 텍스트만 저장했습니다. 다른 미저장 내용은 복사한 뒤 원본을 다시 열어 주세요.',
                  'Only the conflicting paragraph’s text was saved in the original folder. Copy any other unsaved edits before reopening the original.',
                )}{' '}
                <a href={'/docs/' + conflict.documentId} target="_blank" rel="noopener noreferrer">
                  {label('사본 열기', 'Open copy')} · {conflict.title} {label('(새 탭)', '(new tab)')}
                </a>
              </>
            ) : label(
              '저장하지 못했습니다. 입력한 내용을 복사한 뒤 문서를 다시 열어 주세요.',
              'Copy your unsaved text before reopening this document.',
            )}
          </p>
        )}
        {pages && database && current && (
          <SourceLinks
            key={'sources-' + current.id}
            host={current}
            linked={linked}
            view={pages}
            ready={synced && (state === '저장됨' || state === '보기 전용')}
            select={select}
          />
        )}
        {pages && pageId && (
          <DatabaseTable
            key={linked?.id ?? pageId}
            rowSlot={setRowSlot}
            linked={Boolean(linked)}
            documentId={id}
            current={linked ?? current}
            view={pages}
            ready={synced && state === '저장됨'}
          />
        )}
        <div className="doc-body" hidden={Boolean(database)} ref={root} />
        {pages && !inactive && !database && pages.pages
          .filter((p) => p.inline && p.parentId === (pageId ?? null))
          .map((source) => (
            <DatabaseTable
              key={source.id}
              embedded
              documentId={id}
              current={source}
              view={pages}
              ready={synced && state === '저장됨' && draft.trim() === doc?.title}
            />
          ))}
      </div>
    </section>
  );
  return (
    <div className="doc-workspace" onClick={follow}>
      <div
        className={expanded ? 'doc-layout tools-open' : 'doc-layout'}
        onKeyDown={(event) => {
          if (event.key !== 'Escape' || event.nativeEvent.isComposing || !expanded ||
              event.defaultPrevented || !more.current?.offsetWidth ||
              !event.currentTarget.contains(event.target as Node) ||
              !((event.target as Element).closest('.doc-more,.doc-extra,.doc-path,.wiki-switch,.page-style')))
            return;
          event.preventDefault();
          expand(false);
          more.current.focus();
        }}
      >
        {documentInfo && tree && (!inactive || documentInfo.isOwner) && (
          <button
            ref={more}
            className="doc-more"
            type="button"
            aria-label={label('문서 도구 더보기', 'More document tools')}
            aria-expanded={expanded}
            onMouseDown={(event) => {
              // 선택한 구절에 댓글이나 제안을 달 수 있게 선택 영역을 보존한다.
              if (root.current?.contains(window.getSelection()?.anchorNode ?? null)) event.preventDefault();
            }}
            onClick={() => expand(!expanded)}
          >
            <Ellipsis size={20} aria-hidden />
          </button>
        )}
        {documentInfo && tree && (
          <PageTree
            loading={loading || !state}
            rowSlot={rowSlot}
            mobileHistory={
              !inactive && !database && (state === '저장됨' || state === '저장 중') ? history : undefined
            }
            newDocument={() => {
              if (!canLeave()) return warn('pending');
              createDocument(true);
            }}
            pendingNavigation={warning === 'pending'}
            linked={Boolean(linked)}
            documentId={id}
            title={documentInfo.title}
            pageId={pageId}
            view={tree}
            ready={
              doc !== undefined && synced && (state === '저장됨' || state === '보기 전용') && draft.trim() === doc.title
            }
            clearWarning={() => warn(undefined)}
          />
        )}
        {paper}
        {creating && doc && pages && !inactive && (
          <Create scope={scope} quick={{ close: () => createDocument(false), canLeave }} />
        )}
      </div>
    </div>
  );
}
export default function Docs({ id, pageId, ...scope }: Scope & { id?: string; pageId?: string }) {
  return id ? <Editor scope={scope} id={id} pageId={pageId} /> : <Create scope={scope} />;
}
