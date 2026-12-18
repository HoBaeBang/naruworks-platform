import { useEffect, useLayoutEffect, useState, useRef } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from 'react-i18next';
import { Link2, Copy, RefreshCw } from 'lucide-react';
import { Modal } from '../Common';
import { ApiError, get, change } from '../api';
import { isPublicKey } from '../publicLogin';
import type { Scope } from '../drive/model';
import type { ReadingText } from './GuestReading';
import './public-reading.css';

type Props = { documentId: string; scope: Scope; ready: (seq: number) => boolean };
type Preview = {
  sessionId: string;
  text: ReadingText | null;
  headSeq: number;
  version: string;
  review: string;
  issued: boolean;
  active: boolean;
};
type Action = 'issue' | 'copy' | 'revoke';

function useLabel() {
  const { i18n } = useTranslation();
  return (ko: string, en: string) => (i18n.language === 'en' ? en : ko);
}
export function ReadingLinkButton(props: Props) {
  const [open, setOpen] = useState(false);
  const title = useLabel()('공개 읽기 링크', 'Public reading link');
  return (
    <>
      <button
        className="reading-open"
        type="button"
        aria-haspopup="dialog"
        onClick={() => setOpen(true)}
      >
        <Link2 aria-hidden size={16} />
        {title}
      </button>
      {open &&
        createPortal(
          <Modal title={title} close={() => setOpen(false)}>
            <ReadingLink {...props} />
          </Modal>,
          document.body,
        )}
    </>
  );
}

async function load(path: string, session: string, signal: AbortSignal) {
  const data = await get<Preview>(path, signal);
  const current = await get<{ sessionId: string }>('/catalog/revision', signal);
  signal.throwIfAborted();
  if (data.sessionId !== session || current.sessionId !== session)
    throw new ApiError(401, 'SESSION_CHANGED');
  return data;
}

function ReadingLink({ documentId, scope, ready }: Props) {
  const label = useLabel();
  const { t } = useTranslation();
  const [view, show] = useState<Preview | null>();
  const [attempt, retry] = useState(0);
  const path = '/docs/documents/' + documentId + '/reading-link';
  const { sessionId, expire } = scope;
  const refresh = () => retry((n) => n + 1);
  useEffect(() => {
    let controller: AbortController;
    let timer: number;
    const stop = () => {
      controller?.abort();
      clearTimeout(timer);
    };
    async function read(cancel: AbortSignal) {
      try {
        const data = await load(
          path,
          sessionId,
          AbortSignal.any([cancel, AbortSignal.timeout(8000)]),
        );
        if (cancel.aborted) return;
        show(data);
        timer = window.setTimeout(() => read(cancel), 5000);
      } catch (error) {
        if (cancel.aborted) return;
        show(null);
        if (error instanceof ApiError && error.status === 401) expire();
      }
    }
    function resume() {
      stop();
      show(undefined);
      if (document.hidden) return;
      controller = new AbortController();
      timer = window.setTimeout(() => read(controller.signal), 0);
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
  }, [path, sessionId, expire, attempt]);
  if (!view)
    return (
      <div className="reading-link" role="status">
        {view === null ? (
          <>
            <p>{label('링크 설정을 확인할 수 없습니다.', 'Could not check the link settings.')}</p>
            <button onClick={refresh}>{t('retry')}</button>
          </>
        ) : (
          t('loading')
        )}
      </div>
    );
  return (
    <Settings
      key={view.review}
      view={view}
      path={path}
      ready={ready}
      scope={scope}
      refresh={refresh}
    />
  );
}

function Settings({
  view,
  path,
  scope,
  ready,
  refresh,
}: {
  view: Preview;
  path: string;
  scope: Scope;
  ready: Props['ready'];
  refresh: () => void;
}) {
  const label = useLabel();
  const { t } = useTranslation();
  const [agreed, agree] = useState(false);
  const [busy, setBusy] = useState(false);
  const [notice, report] = useState<string>();
  const valid = useRef<() => boolean>(() => false);
  const pending = useRef<AbortController | null>(null);
  useLayoutEffect(() => {
    valid.current = () => !document.hidden && ready(view.headSeq);
    return () => {
      valid.current = () => false;
    };
  });
  useLayoutEffect(() => () => pending.current?.abort(), []);
  const synced = ready(view.headSeq);
  async function submit(action: Action) {
    if (pending.current || document.hidden || (action === 'issue' && (!agreed || !valid.current())))
      return;
    const controller = new AbortController();
    pending.current = controller;
    const signal = AbortSignal.any([controller.signal, AbortSignal.timeout(12000)]);
    setBusy(true);
    report(undefined);
    try {
      const response = await change(
        scope.sessionId,
        path,
        {
          signal,
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({
            action,
            version: view.version,
            review: view.review,
            confirm: action === 'issue' && agreed,
          }),
        },
        () => !signal.aborted && !document.hidden && (action === 'revoke' || valid.current()),
      );
      signal.throwIfAborted();
      if (action !== 'copy') {
        refresh();
        return;
      }
      const result: { key: string; version: string } = await response.json();
      const latest = await load(path, scope.sessionId, signal);
      signal.throwIfAborted();
      if (
        !latest.active ||
        result.version !== view.version ||
        latest.review !== view.review ||
        !valid.current() ||
        !isPublicKey(result.key)
      )
        throw new ApiError(409, 'STALE');
      // 원문은 복사할 때만 받아 클립보드로 전달한다. DOM·저장소·조회 캐시에 남기지 않는다.
      await navigator.clipboard.writeText(location.origin + '/read#' + result.key);
      report(t('public.copied'));
    } catch (error) {
      if (controller.signal.aborted) return;
      if (error instanceof ApiError && (error.status === 401 || error.code === 'SESSION_CHANGED'))
        scope.expire();
      agree(false);
      report(
        action === 'copy'
          ? label(
              '복사하지 못했습니다. 링크 상태와 클립보드 권한을 확인해 주세요.',
              'Check the link and clipboard access before copying again.',
            )
          : label(
              '설정을 새로고침하고 공개할 내용을 다시 확인해 주세요.',
              'Refresh the settings and review the text again.',
            ),
      );
    } finally {
      pending.current = null;
      setBusy(false);
    }
  }

  return (
    <div className="reading-link">
      <div className="reading-state">
        <strong>
          {view.active
            ? label('공개 중', 'Public')
            : view.issued
              ? label('변경으로 공개 중단', 'Paused after edits')
              : label('비공개', 'Private')}
        </strong>
        <button
          disabled={busy}
          aria-label={label('링크 설정 새로고침', 'Refresh link settings')}
          onClick={refresh}
        >
          <RefreshCw size={16} aria-hidden />
        </button>
      </div>
      {view.issued && (
        <div className="reading-actions">
          {view.active && (
            <button disabled={busy || !synced} onClick={() => submit('copy')}>
              <Copy size={16} aria-hidden />
              {t('public.copy')}
            </button>
          )}
          <button disabled={busy} onClick={() => submit('revoke')}>
            {label('링크 끄고 회수', 'Revoke link')}
          </button>
        </div>
      )}
      {notice && <p role="status">{notice}</p>}
      <p>
        {label(
          '주소를 가진 누구나 로그인 없이 아래 제목과 문장만 읽을 수 있습니다. 하위 페이지, 표, 첨부와 댓글은 공개되지 않습니다.',
          'Anyone with the link can read only the title and text below without signing in. Child pages, tables, attachments and comments stay private.',
        )}
      </p>
      {view.text ? (
        <article tabIndex={0} aria-label={label('공개할 내용', 'Text to publish')}>
          <h3>{view.text.title}</h3>
          {view.text.lines.map((text, i) => (
            <p key={i}>{text}</p>
          ))}
        </article>
      ) : (
        <p role="status">
          {label(
            '공개할 수 있는 제목과 일반 문단이 필요합니다. 주소·참조·서식이 있는 문단은 제외하며, 최대 500개 블록·128 KiB까지 지원합니다.',
            'A suitable title and plain paragraph are required. Addresses, references and formatting are excluded. The limit is 500 blocks or 128 KiB.',
          )}
        </p>
      )}
      <p className="reading-hint">
        {label(
          '개인정보를 확인해 주세요. 제목이 바뀌거나 새 편집이 승인되면 공개가 중단됩니다. 새 링크를 만들면 이전 주소는 사용할 수 없습니다.',
          'Check for personal information. A title change or approved edit stops access. A new link replaces the old one.',
        )}
      </p>
      {!synced ? (
        <p role="status">
          {label(
            '저장과 연결 상태를 확인해 주세요.',
            'Check for unsaved changes or connection issues.',
          )}
        </p>
      ) : (
        view.text && (
          <>
            <label>
              <input
                type="checkbox"
                disabled={busy}
                checked={agreed}
                onChange={(e) => agree(e.currentTarget.checked)}
              />
              {label(
                '위 내용을 확인했으며 누구나 읽을 수 있도록 공개합니다.',
                'I reviewed this text and agree to make it public.',
              )}
            </label>
            <button
              className="reading-issue"
              disabled={!agreed || busy}
              onClick={() => submit('issue')}
            >
              {view.issued
                ? label('새 링크로 교체', 'Replace link')
                : label('공개 링크 만들기', 'Create public link')}
            </button>
          </>
        )
      )}
    </div>
  );
}
