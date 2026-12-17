import { useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { ApiError, change, get } from '../api';
import { type Scope, useDriveError } from '../drive/model';
import './access-requests.css';

type Kind = 'view' | 'comment' | 'suggestion' | 'edit';
type Ticket = { id: string; kind: Kind; expiresAt: number };
function expiry(ticket: Ticket, en: boolean) {
  const date = new Date(ticket.expiresAt * 1000).toLocaleString(en ? 'en' : 'ko', {
    dateStyle: 'medium',
    timeStyle: 'short',
  });
  return en ? 'Expires ' + date : date + ' 만료';
}
type Own = { request: (Ticket & { state: 'pending' | 'approved' | 'declined' }) | null };
type Inbox = { requests: (Ticket & { name: string })[] };
type Props = { scope: Scope; id: string };
type Action = { method: 'POST' | 'DELETE' | 'PUT'; suffix?: string; body?: object };

function useRequests<T>({ scope, id }: Props, owner: boolean, file?: string) {
  const en = useTranslation().i18n.language === 'en';
  const names = en
    ? { view: 'View', comment: 'Comment', suggestion: 'Suggest', edit: 'Edit' }
    : { view: '열람', comment: '댓글', suggestion: '제안', edit: '편집' };
  const cache = useQueryClient();
  const path = '/docs/documents/' + encodeURIComponent(id) + '/access-request' + (owner ? 's' : '');
  const queryKey = ['docs-access', scope.sessionId, path];
  const check = <D extends { sessionId: string }>(value: D) => {
    if (value.sessionId !== scope.sessionId) throw new ApiError(401, 'SESSION_CHANGED');
    return value;
  };
  const query = useQuery({
    queryKey,
    queryFn: async ({ signal }) => check(await get<T & { sessionId: string }>(path, signal)),
    retry: false,
    gcTime: 0,
    refetchInterval: ({ state }) =>
      state.error instanceof ApiError && [401, 403, 404].includes(state.error.status) ? false : 2000,
  });
  const update = useMutation({
    mutationFn: async ({ method, suffix = '', body }: Action) => {
      const response = await change(scope.sessionId, path + suffix, {
        method,
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(body),
      });
      check(await response.json());
    },
    onSettled: async () => {
      await cache.invalidateQueries({ queryKey });
      if (file)
        await cache.invalidateQueries({ queryKey: ['drive', scope.sessionId, 'shares', file] });
    },
    gcTime: 0,
  });
  // 연결이 끊긴 문서의 상태 조회는 화면을 비우고, 로그인 전환은 기존 카탈로그가 처리한다.
  useDriveError(owner ? query.error : null, scope.expire);
  useDriveError(update.error, scope.expire);
  return { en, names, data: query.isError ? undefined : query.data, update };
}

export function Applicant(
  props: Props & { viewer: boolean; comment?: boolean; suggestion?: boolean },
) {
  const { en, names, data, update } = useRequests<Own>(props, false);
  if (!data) return null;
  const ticket = data.request;
  const pending = ticket?.state === 'pending';
  const approved = ticket?.state === 'approved';
  const reopen = approved && (!props.viewer || ticket.kind === 'edit');
  const choices: Kind[] = props.viewer ? ['comment', 'suggestion', 'edit'] : ['view'];
  return (
    <section className="doc-applicant">
      {ticket && (
        <strong role="status">
          {names[ticket.kind]}{' '}
          {pending
            ? en
              ? 'request sent'
              : '요청 접수됨'
            : approved
              ? en
                ? 'approved'
                : '승인됨'
              : en
                ? 'declined'
                : '거절됨'}
          <code> · {ticket.id.slice(0, 8)}</code>
        </strong>
      )}
      {pending && (
        <span>
          {en
            ? 'Compare the 8-character code with the owner. If access changed, cancel and send a new request.'
            : '소유자와 8자리 번호를 대조하세요. 공유 상태가 바뀌었다면 취소 후 다시 요청하세요.'}{' '}
          {expiry(ticket, en)}
        </span>
      )}
      {pending ? (
        <button
          disabled={update.isPending}
          onClick={() => update.mutate({ method: 'DELETE', suffix: '/' + ticket.id })}
        >
          {en ? 'Cancel request' : '요청 취소'}
        </button>
      ) : reopen ? (
        <button onClick={() => window.location.assign('/docs/' + encodeURIComponent(props.id))}>
          {en ? 'Open document' : '문서 열기'}
        </button>
      ) : (
        <>
          <span>
            {props.viewer
              ? en
                ? 'Request more access'
                : '추가 권한 요청'
              : en
                ? 'Viewing requires permission to download the original.'
                : '열람하려면 원문 다운로드 허용이 필요합니다.'}
          </span>
          {choices
            .filter(
              (kind) =>
                !(
                  (kind === 'comment' && props.comment) ||
                  (kind === 'suggestion' && props.suggestion)
                ),
            )
            .map((kind) => (
              <button
                key={kind}
                disabled={update.isPending}
                onClick={() =>
                  update.mutate({ method: 'POST', body: { kind, previousId: ticket?.id } })
                }
              >
                {en ? 'Request ' + names[kind].toLowerCase() : names[kind] + ' 요청'}
              </button>
            ))}
        </>
      )}
      {update.isError && (
        <span role="alert">
          {update.error instanceof ApiError && update.error.code === 'ACCESS_REQUEST_LIMIT'
            ? en
              ? 'You have requests for 50 addresses. Cancel one or wait until it expires.'
              : '요청한 주소가 50개입니다. 기존 요청을 취소하거나 만료 후 다시 시도하세요.'
            : en
              ? 'Check your access and try again.'
              : '현재 권한을 확인한 뒤 다시 시도하세요.'}
        </span>
      )}
    </section>
  );
}

export function PendingRequests(props: Props & { file: string }) {
  const { en, names, data, update } = useRequests<Inbox>(props, true, props.file);
  const [confirmed, confirm] = useState('');
  const decide = ({ id, kind }: Ticket, approve: boolean) => {
    confirm('');
    update.mutate({
      method: 'PUT',
      suffix: '/' + id,
      body: { kind, approve, downloadAllowed: confirmed === id && approve },
    });
  };
  if (!data || (!data.requests.length && !update.isError && !update.isSuccess)) return null;
  return (
    <section className="doc-pending">
      {!!data.requests.length && (
        <h3>
          {en ? 'Access requests' : '권한 요청'} · {data.requests.length}
        </h3>
      )}
      {!!data.requests.length && (
        <span>
          {en
            ? 'Names may match. Compare the 8-character code with the requester before approving.'
            : '이름이 같을 수 있습니다. 승인 전에 요청인과 8자리 번호를 대조하세요.'}
        </span>
      )}
      {data.requests.map((r) => (
        <div className="doc-ticket" key={r.id}>
          <strong>
            {r.name} · {names[r.kind]} <code>{r.id.slice(0, 8)}</code>
          </strong>
          <small>{expiry(r, en)}</small>
          {r.kind === 'edit' && (
            <span>
              {en
                ? 'Changes the role to editor. Separate viewer options are cleared.'
                : '편집자로 변경하면 보기 전용 댓글·제안 설정은 해제됩니다.'}
            </span>
          )}
          <label>
            <input
              type="checkbox"
              checked={confirmed === r.id}
              disabled={update.isPending}
              onChange={(e) => confirm(e.target.checked ? r.id : '')}
            />
            {en ? 'Allow original download' : '원문 다운로드 허용'}
          </label>
          <div>
            <button
              type="button"
              className="drive-btn"
              disabled={update.isPending}
              onClick={() => decide(r, false)}
            >
              {en ? 'Decline' : '거절'}
            </button>
            <button
              type="button"
              className="drive-btn primary"
              disabled={update.isPending || confirmed !== r.id}
              onClick={() => decide(r, true)}
            >
              {en ? 'Approve' : '승인'}
            </button>
          </div>
        </div>
      ))}
      {update.isError && (
        <span role="alert">
          {en ? 'Check the current requests.' : '현재 요청 목록을 확인하세요.'}
        </span>
      )}
      {update.isSuccess && !data.requests.length && (
        <span role="status">{en ? 'Request processed.' : '요청을 처리했습니다.'}</span>
      )}
    </section>
  );
}
