import { useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { Check, FilePenLine, X } from 'lucide-react';
import { Modal } from '../Common';
import { ApiError, change, get } from '../api';
import { useThreadTarget, matchAnchor, type ThreadView, type TextAnchor } from './threadSelection';
import {
  type SuggestedFormat,
  FormatEditor,
  FormatPreview,
  formatLabel,
  changesFormat,
} from './FormatSuggestion';
import './page-threads.css';

type Props = ThreadView & {
  sessionId: string;
  documentId: string;
  pageId?: string;
  title: string;
  editor: boolean;
};
type Suggestion = {
  id: string;
  insertion: boolean;
  format?: SuggestedFormat;
  state: 'pending' | 'accepted' | 'rejected' | 'changed' | 'deleted';
  text: string | null;
  anchor: TextAnchor | null;
  author: string | null;
  mine: boolean;
  createdAt: number;
};
type Result = {
  sessionId: string;
  headSeq: number;
  canPropose: boolean;
  canDecide: boolean;
  suggestions: Suggestion[];
};
type Command =
  | { action: 'insert'; anchor: TextAnchor; text: string }
  | { action: 'format'; anchor: TextAnchor; format: SuggestedFormat }
  | { action: 'delete'; anchor: TextAnchor }
  | { action: 'decide'; suggestionId: string; baseSeq: number; accept: boolean };
type SuggestionRequest = Command & { changeId: string };

function useLabel() {
  const en = useTranslation().i18n.language === 'en';
  return (ko: string, english: string) => (en ? english : ko);
}

export function SuggestionButton(props: Props) {
  const l = useLabel();
  const { draft, panel, show, clear, close, jump } = useThreadTarget(props, true);
  const title = l('제안', 'Suggestions');
  const label = draft ? l('본문 수정 제안', 'Suggest an edit') : title;
  return (
    <>
      <button
        className="thread-open"
        type="button"
        aria-haspopup="dialog"
        aria-label={label}
        aria-keyshortcuts={draft ? 'Control+Alt+J Meta+Alt+J' : undefined}
        title={draft ? label + ' (Ctrl/⌘ + Alt + J)' : title}
        onMouseDown={(e) => {
          if (draft) e.preventDefault();
        }}
        onClick={show}
      >
        <FilePenLine size={16} aria-hidden />
        {title}
      </button>
      {panel &&
        createPortal(
          <Modal title={title} close={close}>
            <Panel
              key={[
                props.sessionId,
                props.documentId,
                props.pageId,
                props.selectable,
                props.editor,
              ].join(':')}
              {...props}
              draft={panel.draft}
              clear={clear}
              jump={jump}
            />
          </Modal>,
          document.body,
        )}
    </>
  );
}

function useSuggestionDraft(view: ThreadView, draft?: TextAnchor) {
  // 문단 객체는 실시간으로 갱신되므로 처음 선택한 시점의 불변 본문과 서식을 보관한다.
  const [original] = useState(() => {
    const p = draft && matchAnchor(view, draft);
    return p && { doc: p.view.state.doc, kind: p.row.dataset.kind, parent: p.parentId };
  });
  const [mode, choose] = useState(draft?.quote ? 'after' : 'before');
  const [text, set] = useState('');
  const [format, setFormat] = useState<SuggestedFormat>({ kind: 'bold', remove: false });
  const anchor = draft && view.seq !== undefined ? { ...draft, baseSeq: view.seq } : undefined;
  const p = anchor && matchAnchor(view, anchor);
  const unchanged =
    p &&
    original &&
    original.parent === p.parentId &&
    original.kind === p.row.dataset.kind &&
    original.doc.eq(p.view.state.doc);
  return { anchor: unchanged ? anchor : undefined, mode, choose, text, set, format, setFormat };
}

function Panel(
  props: Props & { draft?: TextAnchor; clear: () => void; jump: (a: TextAnchor) => void },
) {
  const { sessionId, documentId, pageId, draft, clear, jump, seq } = props;
  const l = useLabel();
  const path =
    '/docs/documents/' + documentId + '/suggestions' + (pageId ? '?pageId=' + pageId : '');
  const listPath = path + (pageId ? '&' : '?') + 'includeFormatting=true';
  const [history, setHistory] = useState(false);
  const form = useSuggestionDraft(props, draft);
  const queryKey = ['docs-suggestions', sessionId, path, seq, !!props.selectable, props.editor];
  const client = useQueryClient();
  const query = useQuery({
    queryKey,
    retry: false,
    gcTime: 0,
    refetchInterval: 2000,
    enabled: seq !== undefined,
    queryFn: async ({ signal }) => {
      const result = await get<Result>(
        listPath,
        AbortSignal.any([signal, AbortSignal.timeout(7000)]),
      );
      if (result.sessionId !== sessionId) throw new ApiError(401, 'SESSION_CHANGED');
      return result;
    },
  });
  const pending = useRef<{ proposal?: SuggestionRequest; decision?: SuggestionRequest }>({});
  const update = useMutation({
    mutationFn: async (body: SuggestionRequest) => {
      await change(sessionId, path, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(body),
      });
    },
    gcTime: 0,
    retry: (count, error) => count === 0 && !(error instanceof ApiError),
    onSettled: () => client.invalidateQueries({ queryKey: ['docs-suggestions', sessionId, path] }),
    onError: (error, body) => {
      // 서버가 오래된 순번을 거절했다면 다음 시도는 현재 순번에서 시작한다.
      if (error instanceof ApiError && error.status === 409 && body.action !== 'decide')
        pending.current.proposal = undefined;
    },
    onSuccess: (_, body) => {
      delete pending.current[body.action === 'decide' ? 'decision' : 'proposal'];
      if (body.action !== 'decide') clear();
    },
  });
  function send(body: Command) {
    if (update.isPending) return;
    const key = body.action === 'decide' ? 'decision' : 'proposal';
    const last = pending.current[key];
    // 응답이 유실된 동안 다른 문단이 바뀌어도 원래 순번과 변경 번호를 함께 재전송한다.
    if (last) {
      const retry = { ...body, changeId: last.changeId };
      if (retry.action !== 'decide' && last.action !== 'decide')
        retry.anchor = { ...retry.anchor, baseSeq: last.anchor.baseSeq };
      if (JSON.stringify(retry) === JSON.stringify(last)) {
        update.mutate(last);
        return;
      }
    }
    const request = { ...body, changeId: crypto.randomUUID() };
    pending.current[key] = request;
    update.mutate(request);
  }

  const result = query.isError ? undefined : query.data;
  if (!result || result.headSeq !== seq)
    return (
      <div className="doc-threads" role="status">
        {query.isError
          ? l(
              '제안을 열 수 없습니다. 권한을 확인하세요.',
              'Cannot open suggestions. Check your access.',
            )
          : l('본문 위치 확인 중…', 'Checking text position…')}
      </div>
    );
  const create = result.canPropose && props.selectable;
  const decide = result.canDecide && props.editor;
  const open = result.suggestions.filter((s) => s.state === 'pending');
  const closed = result.suggestions.filter((s) => s.state !== 'pending');
  const list = history ? closed : open;
  const states = {
    accepted: l('수락됨', 'Accepted'),
    rejected: l('거절됨', 'Rejected'),
    changed: l('본문 변경됨', 'Text changed'),
    deleted: l('본문 삭제됨', 'Text deleted'),
  };
  return (
    <section className="doc-threads">
      <strong className="thread-title">{props.title}</strong>
      <div className="thread-filter" role="group" aria-label={l('제안 상태', 'Suggestion status')}>
        {[false, true].map((old) => (
          <button key={String(old)} aria-pressed={history === old} onClick={() => setHistory(old)}>
            {old ? l('기록', 'History') : l('검토 중', 'Pending')} ·{' '}
            {old ? closed.length : open.length}
          </button>
        ))}
      </div>
      {!history &&
        (create ? (
          draft ? (
            form.anchor ? (
              <Compose
                form={form}
                draft={form.anchor}
                view={props}
                disabled={update.isPending}
                send={send}
              />
            ) : (
              <p role="status">
                {l(
                  '본문이 바뀌었습니다. 닫고 다시 선택하세요.',
                  'Text changed. Close and select again.',
                )}
              </p>
            )
          ) : (
            <p className="thread-empty">
              {l(
                '본문을 선택하거나 삽입할 곳에 커서를 놓고 제안을 여세요. 편집자가 수락하면 본문이 바뀝니다.',
                'Select text or place the cursor, then open Suggestions. The text changes when an editor accepts.',
              )}
            </p>
          )
        ) : (
          <p>{l('읽기 전용', 'Read only')}</p>
        ))}
      {update.isError && (
        <p role="alert">
          {update.error instanceof ApiError
            ? l(
                '저장하지 못했습니다. 최신 본문과 권한을 확인하세요.',
                'Could not save. Check the latest text and access.',
              )
            : l(
                '저장 결과를 확인하지 못했습니다. 제안 목록을 확인하고 이 창에서 다시 시도하세요.',
                'Save status unknown. Check the suggestions and retry in this window.',
              )}
        </p>
      )}
      {update.isSuccess && (
        <span role="status">
          {update.variables.action === 'decide'
            ? update.variables.accept
              ? l('제안을 수락했습니다.', 'Suggestion accepted.')
              : l('제안을 거절했습니다.', 'Suggestion rejected.')
            : l('제안을 등록했습니다.', 'Suggestion submitted.')}
        </span>
      )}
      {!list.length && (
        <p className="thread-empty">
          {history
            ? l('제안 기록이 없습니다.', 'No past suggestions.')
            : l('검토할 제안이 없습니다.', 'No pending suggestions.')}
        </p>
      )}
      {list.map((item) => {
        const name = item.author ?? l('회원', 'Member');
        const anchor = item.anchor;
        const current = anchor && matchAnchor(props, anchor);
        return (
          <article className="thread suggestion" key={item.id}>
            <div className="thread-by">
              <span aria-hidden>{Array.from(name)[0]}</span>
              <strong>
                {name}
                {item.mine && l(' (나)', ' (You)')}
              </strong>
              <time>
                {new Date(item.createdAt * 1000).toLocaleString(l('ko', 'en'), {
                  dateStyle: 'short',
                  timeStyle: 'short',
                })}
              </time>
            </div>
            <strong>
              {item.format
                ? formatLabel(item.format, l)
                : item.insertion
                  ? l('삽입 제안', 'Insertion')
                  : l('삭제 제안', 'Deletion')}
            </strong>
            {item.state !== 'pending' ? (
              <span>
                {item.format && item.state === 'changed'
                  ? l('본문 또는 서식 변경됨', 'Text or formatting changed')
                  : states[item.state]}
              </span>
            ) : current && anchor ? (
              <>
                {item.format ? (
                  <FormatPreview anchor={anchor} marks={current.marks} format={item.format} />
                ) : (
                  <Preview view={props} anchor={anchor} text={item.text} />
                )}
                <div className="thread-actions">
                  <button onClick={() => jump(anchor)}>{l('원문으로 이동', 'Go to text')}</button>
                  {decide &&
                    [true, false].map((accept) => (
                      <button
                        key={String(accept)}
                        disabled={update.isPending}
                        onClick={() =>
                          send({
                            action: 'decide',
                            suggestionId: item.id,
                            baseSeq: result.headSeq,
                            accept,
                          })
                        }
                      >
                        {accept ? <Check aria-hidden size={16} /> : <X aria-hidden size={16} />}
                        {accept ? l('수락', 'Accept') : l('거절', 'Reject')}
                      </button>
                    ))}
                </div>
              </>
            ) : (
              <span>{l('본문 위치 확인 중…', 'Checking text position…')}</span>
            )}
          </article>
        );
      })}
    </section>
  );
}

function Preview({
  view,
  anchor,
  text,
}: {
  view: ThreadView;
  anchor: TextAnchor;
  text: string | null;
}) {
  const row = matchAnchor(view, anchor);
  if (!row) return null;
  const before = Array.from(row.text.slice(0, anchor.start));
  const after = Array.from(row.text.slice(anchor.end));
  return (
    <blockquote className="suggestion-preview">
      {before.length > 24 && '…'}
      {before.slice(-24).join('')}
      {text === null ? <del>{anchor.quote}</del> : <ins>{text || '│'}</ins>}
      {after.slice(0, 24).join('')}
      {after.length > 24 && '…'}
    </blockquote>
  );
}

function Compose({
  form,
  draft,
  view,
  send,
  disabled,
}: {
  form: ReturnType<typeof useSuggestionDraft>;
  draft: TextAnchor;
  view: ThreadView;
  send: (body: Command) => void;
  disabled: boolean;
}) {
  const l = useLabel();
  const { mode, choose, text, set, format, setFormat } = form;
  const remove = mode === 'delete';
  const formatting = mode === 'format';
  const marks = matchAnchor(view, draft)?.marks ?? [];
  const unchanged = formatting && !changesFormat(draft, marks, format);
  const at = mode === 'before' ? draft.start : draft.end;
  const anchor = remove ? draft : { ...draft, start: at, end: at, quote: '' };
  const size = Array.from(text).length;
  const blocked =
    disabled || unchanged || (!formatting && !remove && (!text.trim() || size > 2000));
  return (
    <form
      className="thread-compose suggestion"
      onSubmit={(e) => {
        e.preventDefault();
        if (!blocked)
          send(
            formatting
              ? { action: 'format', anchor: draft, format }
              : remove
                ? { action: 'delete', anchor }
                : { action: 'insert', anchor, text },
          );
      }}
    >
      {draft.quote ? (
        <div role="group" aria-label={l('제안 종류', 'Suggestion type')}>
          {[
            ['before', l('앞에 삽입', 'Insert before')],
            ['after', l('뒤에 삽입', 'Insert after')],
            ['delete', l('선택 삭제', 'Delete selection')],
            ['format', l('서식', 'Format')],
          ].map(([key, label]) => (
            <button
              key={key}
              type="button"
              aria-pressed={mode === key}
              disabled={disabled}
              onClick={() => choose(key)}
            >
              {label}
            </button>
          ))}
        </div>
      ) : (
        <strong>{l('커서에 삽입', 'Insert at cursor')}</strong>
      )}
      {formatting && <FormatEditor format={format} set={setFormat} disabled={disabled} />}
      {!formatting && !remove && (
        <textarea
          aria-label={l('삽입할 내용', 'Text to insert')}
          placeholder={l('삽입할 내용', 'Text to insert')}
          rows={2}
          value={text}
          onChange={(e) => set(e.target.value)}
          disabled={disabled}
        />
      )}
      {formatting ? (
        <FormatPreview anchor={draft} marks={marks} format={format} />
      ) : (
        <Preview view={view} anchor={anchor} text={remove ? null : text} />
      )}
      {unchanged && (
        <small role="status">
          {l(
            '현재 서식과 같습니다. 다른 서식이나 동작을 선택하세요.',
            'No change. Choose another format or action.',
          )}
        </small>
      )}
      <div>
        {!formatting && !remove && <small>{size} / 2,000</small>}
        <button type="submit" disabled={blocked}>
          {l('제안 등록', 'Submit suggestion')}
        </button>
      </div>
    </form>
  );
}
