import { lazy, Suspense, useEffect, useLayoutEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Link, Navigate, useLocation } from 'react-router-dom';
import { Moon, Sun } from 'lucide-react';
import { ApiError, googleStart, type Language, type Theme } from './api';
import { deviceLanguage } from './i18n';
import { Brand, DocumentContent, Feedback, Footer, LanguageSwitch } from './Common';
import { PublicViewer } from './PublicViewer';
import {
  startGuestFormLogin,
  clearPublicLogin,
  readPublicLogin,
  startPublicLogin,
} from './publicLogin';
import { Home } from './Home';
import { useSession } from './useSession';

const GuestReading = lazy(() => import('./docs/GuestReading'));
const PublicForm = lazy(() => import('./docs/PublicForm'));
type ReturnLink = { key: string; guest: boolean };
function useTheme(theme: Theme) {
  const [dark, setDark] = useState(false);
  useLayoutEffect(() => {
    const media = matchMedia('(prefers-color-scheme: dark)');
    function update() {
      const enabled = theme === 'dark' || (theme === 'system' && media.matches);
      document.documentElement.dataset.theme = enabled ? 'dark' : 'light';
      setDark(enabled);
    }
    update();
    media.addEventListener('change', update);
    return () => media.removeEventListener('change', update);
  }, [theme]);
  return dark;
}

function Login({ expired, shareKey }: { expired: boolean; shareKey?: ReturnLink }) {
  const { t } = useTranslation();
  const { pathname, search, hash } = useLocation();
  const [withdrawn] = useState(() => sessionStorage.getItem('naru.withdrawn') === 'yes');
  useEffect(() => {
    sessionStorage.removeItem('naru.withdrawn');
  }, []);
  const path =
    pathname === '/login'
      ? (new URLSearchParams(search).get('returnTo') ?? '/')
      : pathname + search;
  return (
    <main id="main">
      <section className="login">
        <img className="emblem" src="/brand/paperboat.svg" alt="" />
        <strong>NaruWorks</strong>
        <h1>{t('loginTitle')}</h1>
        {withdrawn && <p role="status">{t('prefs.complete')}</p>}
        {expired && <p role="alert">{t('expired')}</p>}
        <a
          className="google"
          href={googleStart(path)}
          onClick={
            pathname === '/docs/forms'
              ? (event) => startPublicLogin(event, hash.slice(1), true)
              : shareKey?.guest
                ? (event) => void startGuestFormLogin(event, shareKey.key)
                : shareKey
                  ? (event) => startPublicLogin(event, shareKey.key)
                  : undefined
          }
        >
          <img width="18" height="18" src="/brand/google.svg" alt="" />
          {t('login')}
        </a>
      </section>
    </main>
  );
}

export function App() {
  const { pathname, hash, search } = useLocation();
  const [shareKey, setShareKey] = useState<ReturnLink>();
  useLayoutEffect(clearPublicLogin, []);
  useLayoutEffect(() => {
    if (pathname !== '/login') setShareKey(undefined);
  }, [pathname]);
  if (pathname === '/read') {
    return (
      <Suspense fallback={null}>
        <GuestReading key={hash} linkKey={search ? '' : hash.slice(1)} />
      </Suspense>
    );
  }
  if (pathname === '/forms') {
    const key = hash.slice(1);
    return (
      <PublicViewer key={hash} linkKey={key} onLogin={() => setShareKey({ key, guest: true })}>
        <Suspense fallback={null}>
          <PublicForm linkKey={key} />
        </Suspense>
      </PublicViewer>
    );
  }
  if (pathname === '/share') {
    const key = hash.slice(1);
    return (
      <PublicViewer key={hash} linkKey={key} onLogin={() => setShareKey({ key, guest: false })} />
    );
  }
  const returning = pathname === '/' && new URLSearchParams(search).has('shareLogin');
  return (
    <AccountApp
      key={returning ? 'return' : 'account'}
      returning={returning}
      shareKey={pathname === '/login' && !search && !hash ? shareKey : undefined}
    />
  );
}

function AccountApp({ returning, shareKey }: { returning: boolean; shareKey?: ReturnLink }) {
  const { i18n, t } = useTranslation();
  const { pathname, search } = useLocation();
  const [pendingResume] = useState(() => (returning ? readPublicLogin(search) : null));
  const [resume, setResume] = useState<Awaited<typeof pendingResume> | undefined>(
    pendingResume instanceof Promise ? undefined : pendingResume,
  );
  const { query, session, notice, dismiss, change, isPending, expire } = useSession();
  const doc =
    pathname === '/legal/terms' ? 'terms' : pathname === '/legal/privacy' ? 'privacy' : null;
  const param = doc && new URLSearchParams(search).get('lang');
  const [guestLang, setGuestLang] = useState<Language>(() =>
    param === 'ko' || param === 'en'
      ? param
      : sessionStorage.getItem('naru.language') === 'en'
        ? 'en'
        : sessionStorage.getItem('naru.language') === 'ko'
          ? 'ko'
          : deviceLanguage,
  );
  const [guestTheme, setGuestTheme] = useState<Theme>(() =>
    localStorage.getItem('naru.theme') === 'dark'
      ? 'dark'
      : localStorage.getItem('naru.theme') === 'light'
        ? 'light'
        : 'system',
  );
  const dark = useTheme(session?.theme ?? guestTheme);
  const language = session ? (session.language ?? deviceLanguage) : guestLang;
  useLayoutEffect(() => {
    document.documentElement.lang = language;
    void i18n.changeLanguage(language);
  }, [language, i18n]);
  useEffect(() => {
    document.title = doc ? t(doc) + ' · NaruWorks' : 'NaruWorks';
  }, [doc, t]);
  const failed = query.error;
  useLayoutEffect(() => {
    if (failed) setResume(null);
    else if (pendingResume instanceof Promise) {
      let active = true;
      void pendingResume.then((result) => {
        if (active) setResume(result);
      });
      return () => {
        active = false;
      };
    }
  }, [failed, pendingResume]);
  const unauthorized = failed instanceof ApiError && failed.status === 401;
  const blockedLogin = pathname === '/login/blocked';
  const blocked =
    (blockedLogin && !session) ||
    notice === 'blocked' ||
    (failed instanceof ApiError && failed.code === 'MEMBER_SUSPENDED');
  const controls = (
    <div className="preferences">
      <button
        aria-label={t(dark ? 'light' : 'dark')}
        onClick={() => {
          const theme = dark ? 'light' : 'dark';
          localStorage.setItem('naru.theme', theme);
          setGuestTheme(theme);
        }}
      >
        {dark ? <Sun size={17} /> : <Moon size={17} />}
      </button>
      <LanguageSwitch
        select={(lang) => {
          sessionStorage.setItem('naru.language', lang);
          setGuestLang(lang);
        }}
      />
    </div>
  );
  function content() {
    if (doc)
      return (
        <>
          <header>
            <Brand />
            {!session && controls}
          </header>
          <main id="main" className="legal">
            <DocumentContent kind={doc} />
          </main>
        </>
      );
    if (query.isPending || (returning && resume === undefined))
      return (
        <main id="main">
          <Feedback text={t('loading')} />
        </main>
      );
    if (blocked)
      return (
        <>
          {controls}
          <main id="main">
            <section className="feedback">
              <p role="alert">{t('blocked')}</p>
              <Link
                className="action"
                to="/login"
                replace={blockedLogin}
                onClick={() => {
                  dismiss();
                  void query.refetch();
                }}
              >
                {t('loginAgain')}
              </Link>
            </section>
          </main>
        </>
      );
    if (failed && !unauthorized)
      return (
        <>
          {controls}
          <main id="main">
            <Feedback
              text={t(failed instanceof ApiError && failed.status === 403 ? 'denied' : 'offline')}
              retry={() => void query.refetch()}
            />
          </main>
        </>
      );
    if (returning) {
      if (session && resume && resume.expires > Date.now())
        return (
          <Navigate
            replace
            to={(resume.guest ? '/forms#' : resume.form ? '/docs/forms#' : '/share#') + resume.key}
            state={{ language }}
          />
        );
      return <Navigate replace to="/" />;
    }
    if (!session || unauthorized)
      return (
        <>
          {controls}
          <Login expired={unauthorized || notice === 'expired'} shareKey={shareKey} />
        </>
      );
    if (pathname === '/login' || blockedLogin) return <Navigate to="/" replace />;
    return (
      <Home
        key={session.sessionId}
        session={session}
        change={change}
        busy={isPending}
        expire={expire}
      />
    );
  }
  return (
    <div className={doc || (session && pathname.startsWith('/drive')) ? 'shell plain' : 'shell'}>
      <a className="skip" href="#main">
        {t('skip')}
      </a>
      {content()}
      {notice === 'failed' && (
        <div className="notice" role="alert">
          {t('failed')}
          <button onClick={dismiss}>{t('close')}</button>
        </div>
      )}
      <Footer />
    </div>
  );
}
