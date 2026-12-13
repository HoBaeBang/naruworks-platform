import { useRef, useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { Link2, Copy, Globe2 } from 'lucide-react';
import { Modal, Feedback } from '../Common';
import { change, get } from '../api';
import { type Item, type Scope, useDriveError } from './model';
import { Icon } from './Details';

type Policy = { enabled: boolean; downloadAllowed: boolean };
type Config = Policy & { exists: boolean; linkKey: string | null };
const empty: Config = { exists: false, enabled: false, downloadAllowed: false, linkKey: null };

export function LinkDialog({
  scope,
  item,
  close,
}: {
  scope: Scope;
  item: Item;
  close: () => void;
}) {
  const { t } = useTranslation();
  const cache = useQueryClient();
  const [confirm, setConfirm] = useState(false);
  const [notice, setNotice] = useState('');
  const [allow, setAllow] = useState(false);
  const field = useRef<HTMLInputElement>(null);
  const path = '/drive/files/' + encodeURIComponent(item.id) + '/link';
  const key = ['drive', scope.sessionId, 'link', item.id];
  const config = useQuery({
    queryKey: key,
    queryFn: ({ signal }) => get<Config>(path, signal),
    retry: false,
    gcTime: 0,
    refetchOnWindowFocus: false,
  });
  const update = useMutation({
    mutationFn: async (policy: Policy | null): Promise<Config> => {
      await cache.cancelQueries({ queryKey: key });
      const res = await change(
        scope.sessionId,
        path,
        policy
          ? {
              method: 'PUT',
              headers: { 'Content-Type': 'application/json' },
              body: JSON.stringify(policy),
            }
          : { method: 'DELETE' },
      );
      return policy ? res.json() : empty;
    },
    onMutate: () => setNotice(''),
    onSuccess: (next) => {
      cache.setQueryData(key, next);
      setAllow(false);
      setConfirm(false);
      setNotice('public.changed');
      void cache.invalidateQueries({ queryKey: ['drive', scope.sessionId, 'items'] });
    },
    onError: () => void config.refetch(),
    gcTime: 0,
  });
  useDriveError(config.error, scope.expire);
  useDriveError(update.error, scope.expire);
  const link = config.data;
  const busy = update.isPending || config.isFetching;
  const address = link?.enabled && link.linkKey ? location.origin + '/share#' + link.linkKey : '';
  async function copy() {
    try {
      await navigator.clipboard.writeText(address);
      setNotice('public.copied');
    } catch {
      field.current?.select();
      setNotice('public.manual');
    }
  }
  return (
    <Modal
      title={t('public.title')}
      close={() => {
        if (!update.isPending) close();
      }}
    >
      <div className="link-options">
        <div className="share-file">
          <Icon item={item} />
          {item.name}
        </div>
        {config.isPending ? (
          <Feedback text={t('loading')} />
        ) : config.isError || !link ? (
          <Feedback text={t('failed')} retry={() => void config.refetch()} />
        ) : confirm ? (
          <>
            <p>{t('public.confirm')}</p>
            <div className="grant-buttons">
              <button className="drive-btn" disabled={busy} onClick={() => setConfirm(false)}>
                {t('files.cancel')}
              </button>
              <button
                className="drive-btn danger"
                disabled={busy}
                onClick={() => update.mutate(null)}
              >
                {t('public.remove')}
              </button>
            </div>
          </>
        ) : (
          <>
            <div className="link-intro">
              <Globe2 size={21} />
              <div>
                <strong>{t('public.policy')}</strong>
                <p>{t(link.exists && !link.enabled ? 'public.paused' : 'public.explain')}</p>
              </div>
            </div>
            {address && (
              <div className="grant-search">
                <input
                  aria-label={t('public.address')}
                  readOnly
                  ref={field}
                  value={address}
                  onClick={(e) => e.currentTarget.select()}
                />
                <button className="drive-btn primary" disabled={busy} onClick={copy}>
                  <Copy size={16} />
                  {t('public.copy')}
                </button>
              </div>
            )}
            {link.exists && !link.linkKey && <p role="alert">{t('public.legacy')}</p>}
            <label className="link-permission">
              <input
                type="checkbox"
                disabled={busy}
                checked={link.exists ? link.downloadAllowed : allow}
                onChange={(e) =>
                  link.exists
                    ? update.mutate({ enabled: link.enabled, downloadAllowed: e.target.checked })
                    : setAllow(e.target.checked)
                }
              />
              {t('share.download')}
            </label>
            <div className="grant-buttons">
              {link.exists && (
                <button
                  className="grant-revoke"
                  disabled={busy}
                  onClick={() => {
                    setNotice('');
                    setConfirm(true);
                  }}
                >
                  {t('public.remove')}
                </button>
              )}
              <button
                className={'drive-btn ' + (!link.enabled ? 'primary' : '')}
                disabled={busy}
                onClick={() =>
                  update.mutate({
                    enabled: !link.enabled,
                    downloadAllowed: link.exists ? link.downloadAllowed : allow,
                  })
                }
              >
                <Link2 size={16} />
                {t(
                  !link.exists ? 'public.create' : link.enabled ? 'public.pause' : 'public.resume',
                )}
              </button>
            </div>
          </>
        )}
        {update.isError && <p role="alert">{t('failed')}</p>}
        {notice && <p role="status">{t(notice)}</p>}
      </div>
    </Modal>
  );
}
