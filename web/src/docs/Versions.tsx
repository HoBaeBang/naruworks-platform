import { Fragment, useCallback, useEffect, useId, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from 'react-i18next';
import { ArrowLeft, Clock3, FileClock, RefreshCw } from 'lucide-react';
import { ApiError, get } from '../api';
import { Modal } from '../Common';
import type { Scope } from '../drive/model';
import { RestoreParagraph, type RestoreEditor } from './RestoreParagraph';
import './versions.css';

type Version = {
  id: string;
  number: number;
  createdAt: string;
  title: string;
  snapshotSeq: number;
  threadSeq: number;
};
type Identity = { sessionId: string; documentId: string };
type History = Identity & {
  title: string;
  headSeq: number;
  threadSeq: number;
  current: string | null;
  versions: Version[];
};
type Preview = Identity & {
  revision: string;
  lines: {
    blockId?: string;
    pageId?: string;
    change?: 'added' | 'edited';
    page: boolean;
    depth: number;
    text: string;
  }[];
  changes: { previous: string; added: number; edited: number; removed: number } | null;
};
type Props = { documentId: string; scope: Scope; editor: RestoreEditor };
type Label = (ko: string, en: string) => string;

function useLabel(): Label {
  const { i18n } = useTranslation();
  return (ko, en) => (i18n.language === 'en' ? en : ko);
}

function summary(version: Version, prior: Version | undefined, label: Label) {
  if (!prior || version.number !== prior.number + 1)
    return label('비교할 이전 버전 없음', 'No preceding version');
  const count = version.snapshotSeq - prior.snapshotSeq;
  return (
    [
      version.title !== prior.title && label('제목 변경', 'Title changed'),
      count > 0 && label('본문·구조 변경 ' + count + '건', count + ' content or structure edits'),
      version.threadSeq !== prior.threadSeq && label('댓글·제안 변경', 'Discussion changed'),
    ]
      .filter(Boolean)
      .join(' · ') || label('같은 승인 상태', 'Same approved state')
  );
}

function check(data: Identity, documentId: string, sessionId: string) {
  if (data.sessionId !== sessionId) throw new ApiError(401, 'SESSION_CHANGED');
  if (data.documentId !== documentId) throw new ApiError(404, 'DOCUMENT_UNAVAILABLE');
}

export function VersionsButton(props: Props) {
  const [open, show] = useState(false);
  const dismiss = useCallback(() => show(false), []);
  const label = useLabel();
  const title = label('버전 기록', 'Version history');
  return (
    <>
      <button
        type="button"
        className="version-open"
        onClick={() => show(true)}
        aria-haspopup="dialog"
      >
        <FileClock size={16} aria-hidden />
        {title}
      </button>
      {open &&
        createPortal(
          <Modal title={title} close={dismiss}>
            <Versions {...props} dismiss={dismiss} />
          </Modal>,
          document.body,
        )}
    </>
  );
}

function Versions({ documentId, scope, editor, dismiss }: Props & { dismiss: () => void }) {
  const label = useLabel();
  const { i18n, t } = useTranslation();
  const { sessionId, expire } = scope;
  const [history, show] = useState<History>();
  const [failed, fail] = useState(false);
  const [selected, select] = useState<string>();
  const [attempt, retry] = useState(0);
  const path = '/docs/documents/' + documentId + '/versions';
  const back = useRef<HTMLButtonElement>(null);
  const triggers = useRef(new Map<string, HTMLButtonElement>());
  const last = useRef<string | undefined>(undefined);
  const current = history?.versions.find((version) => version.id === history.current);
  const pending =
    !current ||
    current.snapshotSeq !== history?.headSeq ||
    current.threadSeq !== history?.threadSeq ||
    current.title !== history?.title;
  const version = history?.versions.find((entry) => entry.id === selected);

  useEffect(() => {
    let controller: AbortController;
    let timer: number;
    const stop = () => {
      controller?.abort();
      clearTimeout(timer);
    };
    async function refresh(cancel: AbortSignal) {
      const signal = AbortSignal.any([cancel, AbortSignal.timeout(8000)]);
      try {
        const list = await get<History>(path, signal);
        check(list, documentId, sessionId);
        // 다른 탭에서 세션이 바뀐 뒤 이전 응답이 도착했는지 확인한다.
        const live = await get<{ sessionId: string }>('/catalog/revision', signal);
        signal.throwIfAborted();
        if (live.sessionId !== sessionId) throw new ApiError(401, 'SESSION_CHANGED');
        show(list);
        fail(false);
        timer = window.setTimeout(() => refresh(cancel), 5000);
      } catch (error) {
        if (cancel.aborted) return;
        if (error instanceof ApiError && (error.status === 403 || error.status === 404)) {
          dismiss();
          return;
        }
        show(undefined);
        fail(true);
        if (error instanceof ApiError && error.status === 401) expire();
      }
    }
    function resume() {
      stop();
      show(undefined);
      fail(false);
      if (document.hidden) return;
      controller = new AbortController();
      timer = window.setTimeout(() => refresh(controller.signal), 0);
    }
    resume();
    document.addEventListener('visibilitychange', resume);
    window.addEventListener('focus', resume);
    window.addEventListener('pagehide', stop);
    window.addEventListener('pageshow', resume);
    return () => {
      stop();
      document.removeEventListener('visibilitychange', resume);
      window.removeEventListener('focus', resume);
      window.removeEventListener('pagehide', stop);
      window.removeEventListener('pageshow', resume);
    };
  }, [documentId, path, sessionId, expire, attempt, dismiss]);

  useEffect(() => {
    if (selected && matchMedia('(max-width: 700px)').matches) back.current?.focus();
    if (!selected && last.current) triggers.current.get(last.current)?.focus();
  }, [selected]);

  return (
    <div className="versions" data-selected={Boolean(selected)}>
      {!history ? (
        <div className="version-state" role="status">
          {failed
            ? label('버전 기록을 열 수 없습니다.', 'Version history is unavailable.')
            : t('loading')}
          {failed && <button onClick={() => retry(attempt + 1)}>{t('retry')}</button>}
        </div>
      ) : (
        <>
          <div className="version-head">
            <div>
              <strong>{history.title}</strong>
              <p>
                {label('최신 승인', 'Latest approval')} #{history.headSeq} ·{' '}
                {pending
                  ? label('버전 발행 대기 중', 'Publication pending')
                  : label('발행 완료', 'Published')}
              </p>
            </div>
            <button
              aria-label={label('버전 새로고침', 'Refresh versions')}
              onClick={() => retry(attempt + 1)}
            >
              <RefreshCw size={16} aria-hidden />
            </button>
          </div>
          <p className="version-policy">
            {label(
              '최근 10개를 30일간 보관하며 현재 발행본은 유지합니다.',
              'Up to 10 versions are kept for 30 days. The current publication is retained.',
            )}
          </p>
          {!history.versions.length ? (
            <p role="status" className="version-state">
              {label('아직 발행된 버전이 없습니다.', 'No published versions yet.')}
            </p>
          ) : (
            <div className="version-split">
              <ol aria-label={label('발행된 버전', 'Published versions')}>
                {history.versions.map((entry, i) => (
                  <li key={entry.id}>
                    <button
                      aria-pressed={entry.id === selected}
                      ref={(node) => {
                        if (node) triggers.current.set(entry.id, node);
                        else triggers.current.delete(entry.id);
                      }}
                      onClick={() => {
                        last.current = entry.id;
                        select(entry.id);
                      }}
                    >
                      <span>
                        <b>
                          {label('버전 ', 'Version ')}
                          {entry.number}
                        </b>
                        {entry.id === history.current && <em>{label('현재 발행본', 'Current')}</em>}
                      </span>
                      <strong>{entry.title}</strong>
                      <time dateTime={entry.createdAt}>
                        {new Date(entry.createdAt).toLocaleString(i18n.language, {
                          dateStyle: 'medium',
                          timeStyle: 'medium',
                        })}
                      </time>
                      <span>
                        {label('승인', 'Approval')} #{entry.snapshotSeq}
                      </span>
                      <span>{summary(entry, history.versions[i + 1], label)}</span>
                    </button>
                  </li>
                ))}
              </ol>
              <div className="version-detail" key={selected}>
                {selected && (
                  <button ref={back} className="version-back" onClick={() => select(undefined)}>
                    <ArrowLeft size={16} aria-hidden />
                    {label('버전 목록', 'Versions')}
                  </button>
                )}
                {version ? (
                  <VersionText
                    dismiss={dismiss}
                    editor={editor}
                    current={pending ? undefined : current}
                    version={version}
                    history={history}
                    scope={scope}
                    path={path}
                  />
                ) : (
                  <div className="version-state" role="status">
                    <Clock3 size={24} aria-hidden />
                    {selected
                      ? label(
                          '더 이상 보관하지 않는 버전입니다.',
                          'This version is no longer retained.',
                        )
                      : label(
                          '버전을 선택하면 읽기 전용으로 볼 수 있습니다.',
                          'Select a version for a read-only preview.',
                        )}
                  </div>
                )}
              </div>
            </div>
          )}
        </>
      )}
    </div>
  );
}

function VersionText({
  dismiss,
  editor,
  current,
  version,
  history,
  scope,
  path,
}: {
  dismiss: () => void;
  editor: RestoreEditor;
  current?: Version;
  version: Version;
  history: History;
  scope: Scope;
  path: string;
}) {
  const label = useLabel();
  const { t } = useTranslation();
  const { sessionId, expire } = scope;
  const { documentId } = history;
  const [data, display] = useState<Preview | null>();
  const previewId = useId();
  const [target, select] = useState<'document' | { block: string; previous: string }>();
  const trigger = useRef<HTMLButtonElement | null>(null);
  const lastBlock = useRef<string | undefined>(undefined);
  useEffect(() => {
    if (!target) trigger.current?.focus();
  }, [target]);
  const [attempt, retry] = useState(0);
  useEffect(() => {
    const cancel = new AbortController();
    const signal = AbortSignal.any([cancel.signal, AbortSignal.timeout(15000)]);
    async function read() {
      try {
        const preview = await get<Preview>(path + '/' + version.id, signal);
        check(preview, documentId, sessionId);
        // 읽는 동안 만료되거나 다른 버전으로 바뀐 응답은 표시하지 않는다.
        const fresh = await get<History>(path, signal);
        signal.throwIfAborted();
        check(fresh, documentId, sessionId);
        if (preview.revision !== version.id || !fresh.versions.some((v) => v.id === version.id))
          throw new ApiError(404, 'VERSION_UNAVAILABLE');
        display(preview);
      } catch (error) {
        if (cancel.signal.aborted) return;
        if (error instanceof ApiError && (error.status === 403 || error.status === 404)) {
          dismiss();
          return;
        }
        if (error instanceof ApiError && error.status === 401) expire();
        display(null);
      }
    }
    void read();
    return () => cancel.abort();
  }, [documentId, version.id, path, sessionId, expire, attempt, dismiss]);

  if (!data)
    return (
      <div className="version-state" role="status">
        {data === null
          ? label(
              '저장 파일을 확인할 수 없거나 미리보기 한도를 넘었습니다.',
              'The saved file is unavailable or exceeds the preview limit.',
            )
          : t('loading')}
        {data === null && (
          <button
            onClick={() => {
              display(undefined);
              retry(attempt + 1);
            }}
          >
            {t('retry')}
          </button>
        )}
      </div>
    );
  if (target)
    return (
      <RestoreParagraph
        dismiss={dismiss}
        editor={editor}
        scope={scope}
        path={path}
        documentId={documentId}
        version={version}
        current={current}
        paragraph={target === 'document' ? undefined : target}
        cancel={() => select(undefined)}
        label={label}
      />
    );
  const prior = history.current !== version.id;
  const ready = current && current.number > version.number && editor.ready(history.headSeq);
  const counts = data.changes;
  const before = history.versions.find((v) => v.id === counts?.previous);
  return (
    <article tabIndex={0} aria-label={label('읽기 전용 미리보기', 'Read-only preview')}>
      <div className="version-meta">
        <b>
          {label('버전 ', 'Version ')}
          {version.number} · {label('읽기 전용', 'Read only')}
        </b>
        {counts && before ? (
          <span>
            {label(
              `버전 ${before.number} 대비 추가 ${counts.added} · 수정 ${counts.edited} · 삭제 ${counts.removed}`,
              `From version ${before.number} · ${counts.added} added · ${counts.edited} changed · ${counts.removed} removed`,
            )}
          </span>
        ) : (
          <span>{label('이전 버전과 비교할 수 없습니다.', 'No comparison available.')}</span>
        )}
        <p>
          {label(
            '페이지 제목과 본문 텍스트만 비교하고 표시합니다.',
            'Only page titles and body text are compared and shown.',
          )}
        </p>
        {ready && (
          <button
            className="version-review-all"
            type="button"
            ref={(node) => {
              if (node && !lastBlock.current) trigger.current = node;
            }}
            onClick={() => {
              if (!editor.ready(history.headSeq)) return;
              lastBlock.current = undefined;
              select('document');
            }}
          >
            {label('문서 전체 복원 검토', 'Review full document restoration')}
          </button>
        )}
        {prior && (
          <p>
            {!current
              ? label(
                  '최신 승인본이 발행되면 복원할 수 있습니다.',
                  'Wait for the latest approval to be published before restoring.',
                )
              : !ready
                ? label(
                    '현재 페이지의 편집 권한과 저장·연결 상태를 확인해 주세요.',
                    'Check edit access, saved changes and your connection.',
                  )
                : label(
                    '전체 복원 검토에서 일반 페이지의 꾸미기, 서식, 들여쓰기와 일반 표의 셀을 확인할 수 있습니다. 문서 첫 화면이나 바로 아래 페이지에서는 독립 문단 하나만 선택할 수도 있습니다.',
                    'Review page styles, text formatting, nesting and simple tables before restoring regular pages. On the root or a direct child page you can also restore one independent paragraph.',
                  )}
          </p>
        )}
      </div>
      <h3>{version.title}</h3>
      {data.lines.map((line, index) => {
        const style = { paddingInlineStart: Math.min(line.depth, 5) * 10 };
        const Element = line.page ? 'h4' : 'p';
        return (
          <Fragment key={index}>
            <Element style={style} id={previewId + index}>
              {before && line.change && (
                <span className="version-mark">
                  {line.change === 'added' ? label('추가', 'Added') : label('수정', 'Changed')}
                </span>
              )}
              {line.text}
            </Element>
            {ready && line.blockId && line.pageId === editor.pageId && (
              <button
                className="version-review"
                aria-describedby={previewId + index}
                type="button"
                ref={(node) => {
                  if (node && lastBlock.current === line.blockId) trigger.current = node;
                }}
                onClick={() => {
                  if (!line.blockId || !editor.ready(history.headSeq)) return;
                  lastBlock.current = line.blockId;
                  select({ block: line.blockId, previous: line.text });
                }}
              >
                {label('이 문단 복원 검토', 'Review paragraph restoration')}
              </button>
            )}
          </Fragment>
        );
      })}
    </article>
  );
}
