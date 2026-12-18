import { useEffect, useRef, useState } from 'react';
import { CommentMention, type MentionTarget } from './CommentMention';
import type { AssigneeChoice } from './editor';
import { AtSign } from 'lucide-react';
import { PageSubscription } from './PageSubscription';
import { createPortal } from 'react-dom';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { CheckCircle2, Heart, MessageSquare, PartyPopper, RotateCcw, ThumbsUp } from 'lucide-react';
import { Modal } from '../Common';
import { ApiError, change, get } from '../api';
import { useThreadTarget, matchAnchor, type ThreadView, type TextAnchor } from './threadSelection';
import type { Property } from './editor';
import { type threadRow, focusProperty } from './threadProperty';
import './page-threads.css';

type Target = ThreadView & {
  row?: ReturnType<typeof threadRow>;
  property?: Property;
  feed?: boolean;
  documentId: string;
  pageId?: string;
  title: string;
  sessionId: string;
};
type Entry = {
  editorMention: boolean;
  mentioned: boolean;
  mentionedMe: boolean;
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
  canWrite: boolean;
  anchor?:
    | { state: 'active'; range: TextAnchor }
    | { state: 'property'; propertyId: string }
    | { state: 'deleted' | 'changed' | 'deletedProperty' };
  comments: Entry[];
};
type Result = {
  canMentionEditors: boolean;
  sessionId: string;
  headSeq: number;
  writableProperties: string[];
  canWrite: boolean;
  threads: Discussion[];
};
type Command =
  | { action: 'create'; text: string; mention?: string; propertyId?: string; anchor?: TextAnchor }
  | { action: 'reply'; mention?: string; threadId: string; text: string }
  | { action: 'react'; commentId: string; kind: string; active: boolean }
  | { action: 'resolve'; threadId: string; version: number; resolved: boolean };
const reactions = [
  ['like', ThumbsUp, '좋아요', 'Like'],
  ['heart', Heart, '응원해요', 'Support'],
  ['celebrate', PartyPopper, '축하해요', 'Celebrate'],
] as const;

export function ThreadButton(props: Target) {
  const en = useTranslation().i18n.language === 'en';
  const { draft, panel, show, clear, close, jump } = useThreadTarget(props);
  const [notice, focusNotice] = useState<string>();
  useEffect(() => {
    if (props.feed || props.property) return;
    function visit() {
      const id = /^#comment-([0-9a-f-]{36})$/.exec(location.hash)?.[1];
      if (!id) return;
      focusNotice(id);
      history.replaceState(history.state, '', location.pathname + location.search);
    }
    visit();
    window.addEventListener('hashchange', visit);
    return () => window.removeEventListener('hashchange', visit);
  }, [props.feed, props.property]);
  function dismiss() {
    focusNotice(undefined);
    close();
  }
  const label = props.property
    ? (en ? 'Property comments · ' : '속성 댓글 · ') + props.property.name
    : draft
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
        className={props.property ? 'thread-open thread-property-open' : 'thread-open'}
        aria-haspopup="dialog"
        aria-label={props.feed ? props.title + ' · ' + label : label}
        aria-keyshortcuts={draft ? 'Control+Alt+M Meta+Alt+M' : undefined}
        title={draft ? label + ' (Ctrl/⌘ + Alt + M)' : props.property ? label : undefined}
        onMouseDown={(e) => {
          if (draft) e.preventDefault();
        }}
        onClick={show}
      >
        <MessageSquare aria-hidden size={16} />
        {!props.property && label}
      </button>
      {(panel || notice) &&
        createPortal(
          <Modal title={en ? 'Comments' : '댓글'} close={dismiss}>
            <Panel
              key={props.row?.access}
              {...props}
              draft={panel?.draft}
              notice={notice}
              clear={clear}
              jump={(anchor) => {
                focusNotice(undefined);
                jump(anchor);
              }}
              close={dismiss}
            />
          </Modal>,
          document.body,
        )}
    </>
  );
}

function Panel(
  props: Target & {
    close: () => void;
    draft?: TextAnchor;
    notice?: string;
    clear: () => void;
    jump: (range: TextAnchor) => void;
  },
) {
  const { documentId, pageId, sessionId, title, draft, clear, jump } = props;
  const stale = draft && !matchAnchor(props, draft);
  const en = useTranslation().i18n.language === 'en';
  const l = (ko: string, english: string) => (en ? english : ko);
  const path = '/docs/documents/' + documentId + '/threads' + (pageId ? '?pageId=' + pageId : '');
  const [field, select] = useState(props.property?.id ?? '');
  const row = props.row;
  // 새 권한·본문 순번에서 이전 대화 응답과 임시 입력을 재사용하지 않는다.
  const queryKey = ['docs-threads', sessionId, path, row?.access, row?.seq];
  const cache = useQueryClient();
  const [replyTo, reply] = useState<string>();
  const [closed, filter] = useState<boolean>();
  const focused = useRef<string>(undefined);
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
  const current = !row || row.seq === page.headSeq;
  const fields = new Map(row?.fields.map((p) => [p.id, p]));
  const writable = page.canWrite && (!row || row.enabled);
  const filtered = page.threads.filter(({ anchor }) => {
    if (anchor?.state === 'property')
      return current && fields.has(anchor.propertyId) && (!field || field === anchor.propertyId);
    if (anchor?.state === 'deletedProperty') return current && !field;
    return !field;
  });
  const match = props.notice
    ? filtered.find((t) => t.comments.some((c) => c.id === props.notice))
    : undefined;
  const showClosed = closed ?? match?.resolved ?? false;
  const grouped = filtered.filter((t) => t.resolved === showClosed);
  const disabled = update.isPending;
  return (
    <section className="doc-threads">
      <strong className="thread-title">{title}</strong>
      {!draft && <PageSubscription documentId={documentId} pageId={pageId} sessionId={sessionId} />}
      {current && props.notice && !match && (
        <p role="status">{l('현재 댓글을 열 수 없습니다.', 'This comment is unavailable.')}</p>
      )}
      {row && !draft && (fields.size > 0 || field) && (
        <label className="thread-scope">
          {l('댓글 대상', 'Comment on')}
          <select
            aria-label={l('댓글 대상', 'Comment on')}
            value={field && !fields.has(field) ? 'unavailable' : field}
            disabled={disabled}
            onChange={(event) => {
              select(event.target.value);
              reply(undefined);
            }}
          >
            <option value="">{l('행 페이지 · 모든 댓글', 'Row page · All comments')}</option>
            {field && !fields.has(field) && (
              <option value="unavailable" disabled>
                {l('사용할 수 없는 속성', 'Unavailable property')}
              </option>
            )}
            {row.fields.map((p) => (
              <option key={p.id} value={p.id}>
                {p.name}
              </option>
            ))}
          </select>
        </label>
      )}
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
            {filtered.filter((t) => t.resolved === state).length}
          </button>
        ))}
      </div>
      {!current && field ? (
        <p role="status">{l('속성 확인 중…', 'Checking property…')}</p>
      ) : !writable ||
        (field && (!fields.has(field) || !page.writableProperties.includes(field))) ? (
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
              key={field}
              disabled={disabled || !!stale}
              target={{
                editors: page.canMentionEditors,
                documentId,
                pageId,
                sessionId,
                propertyId: field || undefined,
              }}
              submit={(text, done, mention) =>
                send(
                  {
                    action: 'create',
                    text,
                    mention,
                    anchor: draft,
                    propertyId: field || undefined,
                  },
                  done,
                )
              }
            />
          </>
        )
      )}
      {update.isError && (
        <p role="alert">
          {update.error instanceof ApiError &&
          ['EDITOR_GROUP_CHANGED', 'NO_SHARED_EDITORS'].includes(update.error.code)
            ? l(
                '수신 대상이 바뀌었습니다. 공유 편집자를 다시 선택하거나 멘션을 제거하세요.',
                'Recipients changed. Select shared editors again or remove the mention.',
              )
            : update.error instanceof ApiError &&
                update.error.code === 'COMMENT_MENTION_UNAVAILABLE'
              ? l(
                  '멘션할 회원을 다시 선택하거나 멘션을 제거하세요.',
                  'Choose the person again or remove the mention.',
                )
              : l(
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
              {t.anchor.state === 'deletedProperty' ? (
                <span>{l('속성 삭제됨 · 기록', 'Property deleted · History')}</span>
              ) : t.anchor.state === 'property' ? (
                <PropertyLink
                  name={fields.get(t.anchor.propertyId)!.name}
                  field={t.anchor.propertyId}
                  props={props}
                  close={props.close}
                />
              ) : t.anchor.state === 'active' ? (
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
              <div
                className="thread-entry"
                key={c.id}
                tabIndex={c.id === props.notice ? -1 : undefined}
                ref={(node) => {
                  if (node && c.id === props.notice && focused.current !== c.id) {
                    focused.current = c.id;
                    node.focus();
                    node.scrollIntoView({ block: 'center' });
                  }
                }}
              >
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
                {c.mentioned && (
                  <span className="thread-mentioned">
                    <AtSign size={14} aria-hidden />
                    {c.editorMention
                      ? l('공유 편집자 멘션', 'Shared editors mentioned')
                      : c.mentionedMe
                        ? l('나를 멘션', 'Mentioned you')
                        : l('회원 멘션', 'Member mentioned')}
                  </span>
                )}
                <p>{c.text}</p>
                <div className="thread-reactions">
                  {reactions.map(([kind, Icon, ko, english]) => {
                    const r = c.reactions.find((item) => item.kind === kind);
                    const label = l(ko, english);
                    if ((t.resolved || !t.canWrite || !writable) && !r) return null;
                    return (
                      <button
                        key={kind}
                        title={label}
                        aria-label={label + ' ' + (r?.count ?? 0)}
                        aria-pressed={!!r?.mine}
                        disabled={disabled || !t.canWrite || !writable || t.resolved}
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
            {t.canWrite && writable && !t.resolved && (
              <button
                disabled={disabled}
                aria-expanded={replyTo === t.id}
                onClick={() => reply(replyTo === t.id ? undefined : t.id)}
              >
                <MessageSquare size={15} aria-hidden />
                {l('답글', 'Reply')}
              </button>
            )}
            {writable && t.canResolve && (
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
          {t.canWrite && writable && !t.resolved && replyTo === t.id && (
            <Compose
              replying
              disabled={disabled}
              target={{
                editors: page.canMentionEditors,
                documentId,
                pageId,
                sessionId,
                threadId: t.id,
              }}
              submit={(text, done, mention) =>
                send({ action: 'reply', threadId: t.id, text, mention }, done)
              }
            />
          )}
        </article>
      ))}
    </section>
  );
}

function PropertyLink({
  name,
  field,
  props,
  close,
}: {
  name: string;
  field: string;
  props: Target;
  close: () => void;
}) {
  const en = useTranslation().i18n.language === 'en';
  const label = en ? 'Go to property' : '속성으로 이동';
  return (
    <>
      <strong>{name}</strong>
      {props.feed ? (
        <a href={'/docs/' + props.documentId + '/pages/' + props.pageId + '#doc-property-' + field}>
          {label}
        </a>
      ) : (
        <button
          onClick={() => {
            close();
            requestAnimationFrame(() => focusProperty(field));
          }}
        >
          {label}
        </button>
      )}
    </>
  );
}

function Compose({
  target,
  disabled,
  submit,
  replying = false,
}: {
  disabled: boolean;
  replying?: boolean;
  target: MentionTarget;
  submit: (text: string, done: () => void, mention?: string) => void;
}) {
  const en = useTranslation().i18n.language === 'en';
  const [text, set] = useState('');
  const size = Array.from(text).length;
  const [member, choose] = useState<AssigneeChoice | null>();
  const ready = !disabled && !!text.trim() && size <= 2000 && member !== null;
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
        if (ready)
          submit(
            text,
            () => {
              set('');
              choose(undefined);
            },
            member?.choice,
          );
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
      {member !== undefined && (
        <CommentMention target={target} disabled={disabled} selected={member} choose={choose} />
      )}
      <div>
        {member === undefined && (
          <button
            className="mention-open"
            type="button"
            disabled={disabled}
            onClick={() => choose(null)}
          >
            <AtSign size={15} aria-hidden />
            {en ? 'Mention' : '멘션'}
          </button>
        )}
        <small>{size.toLocaleString(en ? 'en' : 'ko')} / 2,000</small>
        <button type="submit" disabled={!ready}>
          {replying ? (en ? 'Post reply' : '답글 등록') : en ? 'Post comment' : '댓글 등록'}
        </button>
      </div>
    </form>
  );
}
