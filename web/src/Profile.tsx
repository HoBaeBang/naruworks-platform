import { useState } from 'react';
import { useQuery, useMutation, useQueryClient } from '@tanstack/react-query';
import {
  ArrowLeft,
  ChevronRight,
  HardDrive,
  Monitor,
  Moon,
  Sun,
  TriangleAlert,
} from 'lucide-react';
import { Link } from 'react-router-dom';
import { useTranslation } from 'react-i18next';
import { Modal, Feedback } from './Common';
import { type Session, type Language, type Theme, ApiError, get, change } from './api';
import { size, useDriveError, type Scope } from './drive/model';
import { deviceLanguage } from './i18n';
import './profile.css';

type Data = {
  googleName: string;
  googleEmail: string;
  photoUrl: string | null;
  displayName: string | null;
  driveUsedBytes: number;
  language: Language | null;
  theme: Theme;
};
type Patch = { displayName?: string; language?: Language; theme?: Theme };

export function Profile({ session, expire }: { session: Session; expire: () => void }) {
  const { t } = useTranslation();
  const scope = { sessionId: session.sessionId, expire };
  const key = ['account', session.sessionId];
  const cache = useQueryClient();
  const query = useQuery({
    queryKey: key,
    queryFn: ({ signal }) => get<Data>('/account/profile', signal),
    gcTime: 0,
    retry: false,
  });
  const [patch, setPatch] = useState<Patch>({});
  const save = useMutation({
    mutationFn: async (data: Patch): Promise<Data> =>
      (
        await change(scope.sessionId, '/account/profile', {
          method: 'PATCH',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify(data),
        })
      ).json(),
    onSuccess: async (data) => {
      await cache.cancelQueries({ queryKey: key });
      cache.setQueryData(key, data);
      setPatch({});
      await cache.invalidateQueries({ queryKey: ['session'] });
    },
    gcTime: 0,
  });
  useDriveError(query.error, expire);
  useDriveError(save.error, expire);
  const data = query.data;
  if (query.isPending) return <Feedback text={t('loading')} />;
  if (query.isError || !data)
    return <Feedback text={t('failed')} retry={() => void query.refetch()} />;
  const display = patch.displayName ?? data.displayName ?? '';
  const weight = Array.from(display).reduce((n, c) => n + (/[가-힣]/.test(c) ? 2 : 1), 0);
  const valid =
    (!data.displayName && !display) ||
    (/^[가-힣A-Za-z0-9]+$/.test(display) && weight >= 2 && weight <= 20);
  const language = patch.language ?? data.language ?? deviceLanguage;
  const theme = patch.theme ?? data.theme;
  const changes: Patch = {};
  if (display !== (data.displayName ?? '')) changes.displayName = display;
  if (patch.language && patch.language !== data.language) changes.language = patch.language;
  if (theme !== data.theme) changes.theme = theme;
  const dirty = Object.keys(changes).length > 0;
  const edit = (next: Patch) => {
    save.reset();
    setPatch({ ...patch, ...next });
  };
  const error = save.error instanceof ApiError ? save.error.status : 0;
  return (
    <section className="profile-page">
      <Link className="profile-back" to="/">
        <ArrowLeft size={16} />
        {t('home')}
      </Link>
      <h1>{t('profile')}</h1>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          if (dirty && valid && !save.isPending) save.mutate(changes);
        }}
      >
        <div className="profile-id">
          {data.photoUrl?.startsWith('https://') ? (
            <img src={data.photoUrl} alt="" referrerPolicy="no-referrer" />
          ) : (
            <b aria-hidden="true">{Array.from(data.googleName)[0]}</b>
          )}
          <div>
            <strong>{data.googleName}</strong>
            <p>{data.googleEmail}</p>
          </div>
          <small>Google</small>
        </div>
        <fieldset disabled={save.isPending}>
          <div className="profile-row">
            <label htmlFor="display-name">{t('prefs.name')}</label>
            <div>
              <div className="profile-input">
                <input
                  id="display-name"
                  autoComplete="off"
                  placeholder={data.googleName}
                  value={display}
                  aria-invalid={!valid}
                  aria-describedby="name-help"
                  onChange={(e) => edit({ displayName: e.target.value })}
                />
                <span>{weight}/20</span>
              </div>
              <p id="name-help" role={!valid ? 'alert' : undefined}>
                {t('prefs.rules')}
              </p>
            </div>
          </div>
          <div className="profile-row">
            <span>{t('language')}</span>
            <div role="group" aria-label={t('language')} className="profile-options">
              {(['ko', 'en'] as const).map((lang) => (
                <button
                  type="button"
                  key={lang}
                  lang={lang}
                  aria-pressed={language === lang}
                  onClick={() => edit({ language: lang })}
                >
                  {lang === 'ko' ? '한국어' : 'English'}
                </button>
              ))}
            </div>
          </div>
          <div className="profile-row">
            <span>{t('appearance')}</span>
            <div role="group" aria-label={t('appearance')} className="profile-options">
              {(['system', 'light', 'dark'] as const).map((mode, i) => {
                const Icon = [Monitor, Sun, Moon][i];
                return (
                  <button
                    type="button"
                    key={mode}
                    aria-pressed={theme === mode}
                    onClick={() => edit({ theme: mode })}
                  >
                    <Icon size={16} />
                    {t(mode)}
                  </button>
                );
              })}
            </div>
          </div>
          <div className="profile-row">
            <span>{t('prefs.usage')}</span>
            <div className="profile-size">
              <HardDrive size={18} />
              {size(data.driveUsedBytes, language)}
            </div>
          </div>
        </fieldset>
        <div className="profile-actions">
          {save.isError && (
            <span role="alert">
              {t(error === 409 ? 'prefs.taken' : error === 422 ? 'prefs.rules' : 'failed')}
            </span>
          )}
          {save.isSuccess && <span role="status">{t('prefs.saved')}</span>}
          <button className="drive-btn primary" disabled={!dirty || !valid || save.isPending}>
            {t('files.save')}
          </button>
        </div>
      </form>
      <Link className="profile-settings" to="/profile/settings">
        {t('prefs.settings')}
        <ChevronRight size={17} />
      </Link>
    </section>
  );
}

export function Settings({ scope }: { scope: Scope }) {
  const { t, i18n } = useTranslation();
  const [show, setShow] = useState(false);
  const cache = useQueryClient();
  const withdraw = useMutation({
    mutationFn: () => change(scope.sessionId, '/account', { method: 'DELETE' }),
    onSuccess: () => {
      sessionStorage.removeItem('naru.restoreSeen');
      sessionStorage.setItem('naru.language', i18n.language);
      sessionStorage.setItem('naru.withdrawn', 'yes');
      cache.clear();
      window.location.replace('/login');
    },
  });
  useDriveError(withdraw.error, scope.expire);
  const cancel = () => {
    if (!withdraw.isPending) {
      setShow(false);
      withdraw.reset();
    }
  };
  return (
    <section className="profile-page">
      <Link className="profile-back" to="/profile">
        <ArrowLeft size={16} />
        {t('profile')}
      </Link>
      <h1>{t('prefs.settings')}</h1>
      <div className="profile-withdraw">
        <strong>{t('prefs.leave')}</strong>
        <p>{t('prefs.leaveInfo')}</p>
        <button className="drive-btn" onClick={() => setShow(true)}>
          {t('prefs.leave')}
        </button>
      </div>
      {show && (
        <Modal title={t('prefs.sure')} close={cancel}>
          <div className="withdraw-panel">
            <TriangleAlert size={28} />
            <p>{t('prefs.retention')}</p>
            <p>{t('prefs.links')}</p>
            <p>{t('prefs.received')}</p>
            {withdraw.isError && <p role="alert">{t('failed')}</p>}
            <div className="profile-actions">
              <button className="drive-btn" disabled={withdraw.isPending} onClick={cancel}>
                {t('files.cancel')}
              </button>
              <button
                className="drive-btn danger"
                disabled={withdraw.isPending}
                onClick={() => withdraw.mutate()}
              >
                {t('prefs.confirm')}
              </button>
            </div>
          </div>
        </Modal>
      )}
    </section>
  );
}
