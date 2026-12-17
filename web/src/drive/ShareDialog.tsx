import { useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { Search, UserPlus, Users } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { Modal, Feedback } from '../Common';
import { change, get, ApiError } from '../api';
import { useDriveError, type Scope, type Item } from './model';
import { PendingRequests } from '../docs/AccessRequests';
import { Icon } from './Details';
import './sharing.css';

type Person = { memberId: string; effectiveName: string; email: string };
type Grant = Person & { role: 'view' | 'edit'; downloadAllowed: boolean; commentAllowed?: boolean; suggestionAllowed?: boolean };
type Action = { member: Grant; revoke: boolean };

function PersonName({ person }: { person: Person }) {
  return (
    <div className="grant-person">
      <span aria-hidden="true">{Array.from(person.effectiveName)[0]}</span>
      <div>
        <strong>{person.effectiveName}</strong>
        <small>{person.email}</small>
      </div>
    </div>
  );
}

export function ShareDialog({
  scope,
  item,
  close,
}: {
  scope: Scope;
  item: Pick<Item, 'id' | 'name' | 'kind' | 'mimeType' | 'documentId'>;
  close: () => void;
}) {
  const { t, i18n } = useTranslation();
  const en = i18n.language === 'en';
  const permissions = [
    ['commentAllowed', en ? 'Allow comments' : '댓글 허용'],
    ['suggestionAllowed', en ? 'Allow suggestions' : '제안 허용'],
  ] as const;
  const cache = useQueryClient();
  const [email, setEmail] = useState('');
  const [draft, setDraft] = useState<Grant | null>(null);
  const [confirm, setConfirm] = useState(false);
  const [notice, setNotice] = useState('');
  const path = '/drive/files/' + encodeURIComponent(item.id);
  const key = ['drive', scope.sessionId, 'shares', item.id];
  const list = useQuery({
    queryKey: key,
    queryFn: ({ signal }) => get<{ items: Grant[] }>(path + '/shares', signal),
    retry: false,
    gcTime: 0,
  });
  const members = list.data?.items ?? [];
  const lookup = useMutation({
    mutationFn: async (): Promise<Person> =>
      (
        await change(scope.sessionId, path + '/share-recipient-lookup', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ email: email.trim() }),
        })
      ).json(),
    onSuccess(person) {
      setDraft(
        members.find((m) => m.memberId === person.memberId) ?? {
          ...person,
          role: 'view',
          downloadAllowed: false,
        },
      );
      setEmail('');
    },
    gcTime: 0,
  });
  const update = useMutation({
    mutationFn: ({ member, revoke }: Action) =>
      change(
        scope.sessionId,
        path + '/shares/' + encodeURIComponent(member.memberId),
        revoke
          ? { method: 'DELETE' }
          : {
              method: 'PUT',
              headers: { 'Content-Type': 'application/json' },
              body: JSON.stringify({
                role: member.role,
                downloadAllowed: member.role === 'edit' || member.downloadAllowed,
                ...(item.documentId && member.role === 'view' && member.downloadAllowed && {
                  commentAllowed: !!member.commentAllowed,
                  suggestionAllowed: !!member.suggestionAllowed,
                }),
              }),
            },
      ),
    onSuccess: (_, action) => {
      setNotice(action.revoke ? 'share.revoked' : 'share.done');
      setDraft(null);
      setConfirm(false);
    },
    onSettled: async () => {
      await Promise.all([
        cache.invalidateQueries({ queryKey: key }),
        cache.invalidateQueries({ queryKey: ['drive', scope.sessionId, 'items'] }),
      ]);
    },
    gcTime: 0,
  });
  useDriveError(list.error, scope.expire);
  useDriveError(lookup.error, scope.expire);
  useDriveError(update.error, scope.expire);
  const busy = lookup.isPending || update.isPending;
  const existing = members.some((m) => m.memberId === draft?.memberId);
  const reset = () => {
    setNotice('');
    setConfirm(false);
    lookup.reset();
    update.reset();
  };
  const reason = lookup.error instanceof ApiError ? lookup.error.code : '';
  return (
    <Modal
      title={t('share.title')}
      close={() => {
        if (!busy) close();
      }}
    >
      <section className="share-pane">
        <div className="share-file">
          <Icon item={item} />
          {item.name}
        </div>
        {item.documentId && (
          <p>
            {i18n.language === 'en'
              ? 'Naru Docs currently requires edit or download permission to open a document.'
              : '현재 나루닥스 문서는 편집 또는 다운로드 권한이 있어야 열 수 있습니다.'}
          </p>
        )}
        {list.isPending ? (
          <Feedback text={t('loading')} />
        ) : list.isError ? (
          <Feedback text={t('failed')} retry={() => void list.refetch()} />
        ) : (
          <>
            {item.documentId && !draft && <PendingRequests key={item.id} scope={scope} id={item.documentId} file={item.id} />}
            {!draft ? (
              <form
                className="grant-search"
                onSubmit={(e) => {
                  e.preventDefault();
                  if (!busy) {
                    reset();
                    lookup.mutate();
                  }
                }}
              >
                <input
                  aria-label={t('share.address')}
                  type="email"
                  autoComplete="off"
                  required
                  value={email}
                  disabled={busy}
                  placeholder={t('share.address')}
                  onChange={(e) => {
                    setEmail(e.target.value);
                    reset();
                  }}
                />
                <button className="drive-btn primary" disabled={busy || !email.trim()}>
                  <Search size={16} />
                  {t('share.lookup')}
                </button>
              </form>
            ) : (
              <div className="grant-edit">
                <PersonName person={draft} />
                {confirm ? (
                  <p>{t('share.confirm')}</p>
                ) : (
                  <>
                    <div className="grant-options">
                      <select
                        aria-label={t('share.role')}
                        disabled={busy}
                        value={draft.role}
                        onChange={(e) =>
                          setDraft({
                            ...draft,
                            role: e.target.value === 'edit' ? 'edit' : 'view',
                            downloadAllowed: false,
                            commentAllowed: false,
                            suggestionAllowed: false,
                          })
                        }
                      >
                        <option value="view">{t('share.view')}</option>
                        <option value="edit">{t('share.edit')}</option>
                      </select>
                      <label>
                        <input
                          type="checkbox"
                          disabled={busy || draft.role === 'edit'}
                          checked={draft.role === 'edit' || draft.downloadAllowed}
                          onChange={(e) =>
                            setDraft({ ...draft, downloadAllowed: e.target.checked,
                              commentAllowed: false, suggestionAllowed: false })
                          }
                        />
                        {t('share.download')}
                      </label>
                    </div>
                    {item.documentId && draft.role === 'view' && (
                      <fieldset className="grant-review">
                        <legend>{en ? 'Viewer permissions' : '보기 회원의 추가 권한'}</legend>
                        <div className="grant-options">
                          {permissions.map(([key, title]) => (
                            <label key={key}>
                              <input type="checkbox" disabled={busy || !draft.downloadAllowed}
                                checked={!!draft[key] && draft.downloadAllowed}
                                onChange={e => setDraft({ ...draft, [key]: e.target.checked })} />
                              {title}
                            </label>
                          ))}
                        </div>
                        <small>{!draft.downloadAllowed
                          ? en ? 'Allow download first to enable these options.' : '다운로드를 허용하면 선택할 수 있습니다.'
                          : en ? 'Viewers can write comments or suggest edits when allowed. Editing text and accepting or rejecting suggestions require edit access.'
                            : '댓글·제안 작성을 따로 허용할 수 있습니다. 본문 수정과 제안 수락·거절에는 편집 권한이 필요합니다.'}</small>
                      </fieldset>
                    )}
                  </>
                )}
                <div className="grant-buttons">
                  {existing && !confirm && (
                    <button
                      className="grant-revoke"
                      disabled={busy}
                      onClick={() => setConfirm(true)}
                    >
                      {t('share.revoke')}
                    </button>
                  )}
                  <button
                    className="drive-btn"
                    disabled={busy}
                    onClick={() => {
                      reset();
                      setDraft(null);
                    }}
                  >
                    {t('files.cancel')}
                  </button>
                  <button
                    className={'drive-btn ' + (confirm ? 'danger' : 'primary')}
                    disabled={busy}
                    onClick={() => update.mutate({ member: draft, revoke: confirm })}
                  >
                    {!confirm && !existing && <UserPlus size={16} />}
                    {t(confirm ? 'share.revoke' : existing ? 'files.save' : 'share.invite')}
                  </button>
                </div>
              </div>
            )}
            {lookup.isError && (
              <p role="alert">
                {t(
                  reason === 'RECIPIENT_NOT_FOUND'
                    ? 'share.notFound'
                    : reason === 'CANNOT_SHARE_WITH_SELF'
                      ? 'share.self'
                      : 'failed',
                )}
              </p>
            )}
            {update.isError && <p role="alert">{t('failed')}</p>}
            {notice && <p role="status">{t(notice)}</p>}
            <h3>
              <Users size={17} />
              {t('share.people', { count: members.length })}
            </h3>
            {members.map((m) => (
              <div className="grant-row" key={m.memberId}>
                <PersonName person={m} />
                <span>
                  {t('share.' + m.role)}
                  <small>{t(m.downloadAllowed ? 'share.allowed' : 'files.restricted')}</small>
                  {item.documentId && m.role === 'view' && permissions.map(([key, title]) =>
                    m[key] && <small key={key}>{title}</small>)}
                </span>
                <button
                  className="drive-btn"
                  disabled={busy || !!draft}
                  onClick={() => {
                    reset();
                    setEmail('');
                    setDraft(m);
                  }}
                >
                  {t('share.manage')}
                </button>
              </div>
            ))}
            {!members.length && <p className="grant-empty">{t('share.none')}</p>}
          </>
        )}
      </section>
    </Modal>
  );
}
