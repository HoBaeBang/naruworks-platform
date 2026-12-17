import { useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { CheckCircle2, Heart, MessageSquare, PartyPopper, RotateCcw, ThumbsUp } from 'lucide-react';
import { Modal } from '../Common';
import { ApiError, change, get } from '../api';
import { useThreadTarget, matchAnchor, type ThreadView, type TextAnchor } from './threadSelection';
import './page-threads.css';

type Target = ThreadView & {
  documentId: string;
  pageId?: string;
  title: string;
  sessionId: string;
};
type Entry = {
  id: string;
  author: string | null;
  mine: boolean;
  text: string;
  createdAt: number;
  reactions: { kind: string; mine: boolean; count: number }[];
};
type Discussion = {
  id: string;
  version: number;
  resolved: boolean;
  canResolve: boolean;
  anchor?: { state: 'active'; range: TextAnchor } | { state: 'deleted' | 'changed' };
  comments: Entry[];
};
type Result = { sessionId: string; canWrite: boolean; threads: Discussion[] };
type Command =
  | { action: 'create'; text: string; anchor?: TextAnchor }
  | { action: 'reply'; threadId: string; text: string }
  | { action: 'react'; commentId: string; kind: string; active: boolean }
  | { action: 'resolve'; threadId: string; version: number; resolved: boolean };
const reactions = [
  ['like', ThumbsUp, '좋아요', 'Like'],
  ['heart', Heart, '응원해요', 'Support'],
  ['celebrate', PartyPopper, '축하해요', 'Celebrate'],
] as const;

export function ThreadButton(props: Target & { feed?: boolean }) {
  const en = useTranslation().i18n.language === 'en';
  const { draft, panel, show, clear, close, jump } = useThreadTarget(props);
  const label = draft
    ? en
      ? 'Comment on selection'
      : '선택 영역에 댓글'
    : en
      ? 'Comments'
      : '댓글';
  return (
    <>
      <button
        type="button"
        className="thread-open"
        aria-haspopup="dialog"
        aria-label={props.feed ? props.title + ' · ' + label : label}
        aria-keyshortcuts={draft ? 'Control+Alt+M Meta+Alt+M' : undefined}
        title={draft ? label + ' (Ctrl/⌘ + Alt + M)' : undefined}
        onMouseDown={(e) => {
          if (draft) e.preventDefault();
        }}
        onClick={show}
      >
        <MessageSquare aria-hidden size={16} />
        {label}
      </button>
      {panel &&
        createPortal(
          <Modal title={en ? 'Comments' : '댓글'} close={close}>
            <Panel {...props} draft={panel.draft} clear={clear} jump={jump} />
          </Modal>,
          document.body,
        )}
    </>
  );
}

function Panel(
  props: Target & { draft?: TextAnchor; clear: () => void; jump: (range: TextAnchor) => void },
) {
  const { documentId, pageId, sessionId, title, draft, clear, jump } = props;
  const stale = draft && !matchAnchor(props, draft);
  const en = useTranslation().i18n.language === 'en';
  const l = (ko: string, english: string) => (en ? english : ko);
  const path = '/docs/documents/' + documentId + '/threads' + (pageId ? '?pageId=' + pageId : '');
  const queryKey = ['docs-threads', sessionId, path];
  const cache = useQueryClient();
  const [replyTo, reply] = useState<string>();
  const [showClosed, filter] = useState(false);
  const query = useQuery({
    queryKey,
    retry: false,
    gcTime: 0,
    refetchInterval: 2000,
    queryFn: async ({ signal }) => {
      const page = await get<Result>(path, AbortSignal.any([signal, AbortSignal.timeout(7000)]));
      if (page.sessionId !== sessionId) throw new ApiError(401, 'SESSION_CHANGED');
      return page;
    },
  });
  const previous = useRef<{ signature: string; changeId: string } | undefined>(undefined);
  const update = useMutation({
    mutationFn: async (body: Command & { changeId: string }) => {
      const response = await change(sessionId, path, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(body),
      });
      const result: Result = await response.json();
      if (result.sessionId !== sessionId) throw new ApiError(401, 'SESSION_CHANGED');
    },
    retry: (count, error) => count === 0 && !(error instanceof ApiError),
    gcTime: 0,
    onSettled: () => cache.invalidateQueries({ queryKey }),
    onSuccess: (_, body) => {
      previous.current = undefined;
      if (body.action === 'create') clear();
      if (body.action === 'reply') reply(undefined);
      if (body.action === 'resolve') filter(body.resolved);
    },
  });
  function send(command: Command, done?: () => void) {
    if (update.isPending) return;
    const signature = JSON.stringify(command);
    if (previous.current?.signature !== signature)
      previous.current = { signature, changeId: crypto.randomUUID() };
    update.mutate({ ...command, changeId: previous.current.changeId }, { onSuccess: done });
  }
  const page = query.isError ? undefined : query.data;
  if (!page)
    return (
      <div className="doc-threads" role="status">
        {query.isPending
          ? l('불러오는 중…', 'Loading…')
          : l(
              '댓글을 열 수 없습니다. 접근 권한을 확인하세요.',
              'Comments unavailable. Check your access.',
            )}
      </div>
    );
  const grouped = page.threads.filter((t) => t.resolved === showClosed);
  const disabled = update.isPending;
  return (
    <section className="doc-threads">
      <strong className="thread-title">{title}</strong>
      <div className="thread-filter" role="group" aria-label={l('댓글 상태', 'Comment status')}>
        {[false, true].map((state) => (
          <button
            key={String(state)}
            aria-pressed={showClosed === state}
            onClick={() => {
              filter(state);
              reply(undefined);
            }}
          >
            {state ? l('해결됨', 'Resolved') : l('진행 중', 'Open')} ·{' '}
            {page.threads.filter((t) => t.resolved === state).length}
          </button>
        ))}
      </div>
      {!page.canWrite ? (
        <p>{l('읽기 전용', 'Read only')}</p>
      ) : (
        !showClosed && (
          <>
            {draft && (
              <aside className="thread-anchor">
                {stale ? (
                  <span role="status">
                    {l(
                      '본문이 바뀌었습니다. 닫고 다시 선택하세요.',
                      'Text changed. Close and select again.',
                    )}
                  </span>
                ) : (
                  <>
                    <strong>{l('선택한 본문', 'Selected text')}</strong>
                    <blockquote>{draft.quote}</blockquote>
                  </>
                )}
                <button disabled={disabled} onClick={clear}>
                  {l('페이지 댓글로 전환', 'Switch to page comment')}
                </button>
              </aside>
            )}
            <Compose
              disabled={disabled || !!stale}
              submit={(text, done) => send({ action: 'create', text, anchor: draft }, done)}
            />
          </>
        )
      )}
      {update.isError && (
        <p role="alert">
          {l(
            '저장하지 못했습니다. 최신 권한과 댓글 상태를 확인하세요.',
            'Could not save. Check your access and the latest comments.',
          )}
        </p>
      )}
      {!grouped.length && (
        <p className="thread-empty">
          {showClosed
            ? l('해결한 댓글이 없습니다.', 'No resolved comments.')
            : l('진행 중인 댓글이 없습니다.', 'No open comments.')}
        </p>
      )}
      {grouped.map((t) => (
        <article className="thread" key={t.id}>
          {t.anchor && (
            <aside className="thread-anchor">
              {t.anchor.state === 'active' ? (
                props.view && !matchAnchor(props, t.anchor.range) ? (
                  <span>{l('본문 위치 확인 중…', 'Checking text position…')}</span>
                ) : (
                  <>
                    <blockquote>{t.anchor.range.quote}</blockquote>
                    {props.view && (
                      <button
                        onClick={() => {
                          if (t.anchor?.state === 'active') jump(t.anchor.range);
                        }}
                      >
                        {l('원문으로 이동', 'Go to text')}
                      </button>
                    )}
                  </>
                )
              ) : (
                <span>
                  {t.anchor.state === 'deleted'
                    ? l('원문 삭제됨 · 기록', 'Text deleted · History')
                    : l('원문 변경됨 · 기록', 'Text changed · History')}
                </span>
              )}
            </aside>
          )}
          {t.comments.map((c) => {
            const name = c.author ?? l('회원', 'Member');
            return (
              <div className="thread-entry" key={c.id}>
                <div className="thread-by">
                  <span aria-hidden>{Array.from(name)[0]}</span>
                  <strong>
                    {name}
                    {c.mine ? l(' (나)', ' (You)') : ''}
                  </strong>
                  <time>
                    {new Date(c.createdAt * 1000).toLocaleString(en ? 'en' : 'ko', {
                      dateStyle: 'short',
                      timeStyle: 'short',
                    })}
                  </time>
                </div>
                <p>{c.text}</p>
                <div className="thread-reactions">
                  {reactions.map(([kind, Icon, ko, english]) => {
                    const r = c.reactions.find((item) => item.kind === kind);
                    const label = l(ko, english);
                    if ((t.resolved || !page.canWrite) && !r) return null;
                    return (
                      <button
                        key={kind}
                        title={label}
                        aria-label={label + ' ' + (r?.count ?? 0)}
                        aria-pressed={!!r?.mine}
                        disabled={disabled || !page.canWrite || t.resolved}
                        onClick={() =>
                          send({ action: 'react', commentId: c.id, kind, active: !r?.mine })
                        }
                      >
                        <Icon aria-hidden size={15} />
                        {r?.count ?? 0}
                      </button>
                    );
                  })}
                </div>
              </div>
            );
          })}
          <div className="thread-actions">
            {page.canWrite && !t.resolved && (
              <button
                disabled={disabled}
                aria-expanded={replyTo === t.id}
                onClick={() => reply(replyTo === t.id ? undefined : t.id)}
              >
                <MessageSquare size={15} aria-hidden />
                {l('답글', 'Reply')}
              </button>
            )}
            {t.canResolve && (
              <button
                disabled={disabled}
                onClick={() =>
                  send({
                    action: 'resolve',
                    threadId: t.id,
                    version: t.version,
                    resolved: !t.resolved,
                  })
                }
              >
                {t.resolved ? (
                  <RotateCcw aria-hidden size={15} />
                ) : (
                  <CheckCircle2 aria-hidden size={15} />
                )}
                {t.resolved ? l('재개', 'Reopen') : l('해결', 'Resolve')}
              </button>
            )}
          </div>
          {page.canWrite && !t.resolved && replyTo === t.id && (
            <Compose
              replying
              disabled={disabled}
              submit={(text, done) => send({ action: 'reply', threadId: t.id, text }, done)}
            />
          )}
        </article>
      ))}
    </section>
  );
}

function Compose({
  disabled,
  submit,
  replying = false,
}: {
  disabled: boolean;
  replying?: boolean;
  submit: (text: string, done: () => void) => void;
}) {
  const en = useTranslation().i18n.language === 'en';
  const [text, set] = useState('');
  const size = Array.from(text).length;
  const label = replying
    ? en
      ? 'Write a reply'
      : '답글 작성'
    : en
      ? 'Write a comment'
      : '댓글 작성';
  return (
    <form
      className="thread-compose"
      onSubmit={(event) => {
        event.preventDefault();
        if (!disabled && text.trim() && size <= 2000) submit(text, () => set(''));
      }}
    >
      <textarea
        aria-label={label}
        placeholder={label}
        rows={2}
        autoFocus={replying}
        disabled={disabled}
        value={text}
        onChange={(e) => set(e.target.value)}
      />
      <div>
        <small>{size.toLocaleString(en ? 'en' : 'ko')} / 2,000</small>
        <button type="submit" disabled={disabled || !text.trim() || size > 2000}>
          {replying ? (en ? 'Post reply' : '답글 등록') : en ? 'Post comment' : '댓글 등록'}
        </button>
      </div>
    </form>
  );
}
