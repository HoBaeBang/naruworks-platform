import { useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { Search, UserPlus, Users } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { Modal, Feedback } from '../Common';
import { change, get, ApiError } from '../api';
import { useDriveError, type Scope, type Item } from './model';
import { Icon } from './Details';

type Person = { memberId: string; effectiveName: string; email: string };
type Grant = Person & { role: 'view' | 'edit'; downloadAllowed: boolean };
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
  item: Item;
  close: () => void;
}) {
  const { t, i18n } = useTranslation();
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
                            setDraft({ ...draft, downloadAllowed: e.target.checked })
                          }
                        />
                        {t('share.download')}
                      </label>
                    </div>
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
