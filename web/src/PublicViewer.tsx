import { useLayoutEffect, useState, type MouseEvent, type ReactNode } from 'react';
import { Link, useLocation } from 'react-router-dom';
import { useQuery } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import {
  ChevronLeft,
  ChevronRight,
  Download,
  Link2Off,
  LayoutGrid,
  ListTree,
  Eye,
} from 'lucide-react';
import { Brand, Feedback, Footer, LanguageSwitch } from './Common';
import { deviceLanguage } from './i18n';
import { ApiError } from './api';
import { PreviewBody, Icon, type View } from './drive/Details';
import { size } from './drive/model';
import { isPublicKey, sameTab } from './publicLogin';
import './public.css';

type Meta = { name: string; sizeBytes: number; mimeType: string; downloadAllowed: boolean };
async function read<T>(path: string, signal: AbortSignal): Promise<T> {
  const res = await fetch(path, {
    signal,
    credentials: 'omit',
    cache: 'no-store',
    referrerPolicy: 'no-referrer',
  });
  if (!res.ok) throw new ApiError(res.status, 'LINK_UNAVAILABLE');
  return res.json();
}

export function PublicHeader({onLogin,select}:{
  onLogin?: (event:MouseEvent)=>void;
  select:(lang:'ko'|'en')=>void;
}) {
  const {t}=useTranslation();
  return (
      <header>
        <Brand to="/login" onClick={onLogin} />
        <nav className="public-nav">
          <Link to="/login" onClick={onLogin} className="public-apps" aria-label={t('switcher')}>
            <LayoutGrid size={18} />
            <span>{t('switcher')}</span>
          </Link>
          <Link to="/login" onClick={onLogin} className="public-apps" aria-label={t('category')}>
            <ListTree size={18} />
            <span>{t('category')}</span>
          </Link>
        </nav>
        <LanguageSwitch select={select} />
        <Link className="drive-btn primary" to="/login" onClick={onLogin}>
          {t('public.signIn')}
        </Link>
      </header>
  );
}

export function PublicViewer({ linkKey, onLogin, children }: { linkKey: string; onLogin: () => void; children?:ReactNode }) {
  const { state } = useLocation();
  const login = (event: MouseEvent) => {
    if (sameTab(event) && isPublicKey(linkKey)) onLogin();
  };
  const { t, i18n } = useTranslation();
  const [page, setPage] = useState(1);
  const [language, setLanguage] = useState(() => {
    if (state?.language === 'ko' || state?.language === 'en') return state.language;
    const saved = sessionStorage.getItem('naru.language');
    return saved === 'ko' || saved === 'en' ? saved : deviceLanguage;
  });
  useLayoutEffect(() => {
    document.documentElement.lang = language;
    void i18n.changeLanguage(language);
    document.title = 'NaruWorks';
    const theme = localStorage.getItem('naru.theme');
    document.documentElement.dataset.theme =
      theme === 'dark' || (theme !== 'light' && matchMedia('(prefers-color-scheme: dark)').matches)
        ? 'dark'
        : 'light';
  }, [language, i18n]);
  // 주소의 조각 식별자는 최초 HTML 요청에 포함되지 않는다. 조회 캐시에도 원문을 넣지 않는다.
  const [id] = useState(() => crypto.randomUUID());
  const valid = isPublicKey(linkKey);
  const path = '/api/v1/public/links/' + encodeURIComponent(linkKey);
  const query = useQuery({
    queryKey: ['public', id, page],
    enabled: valid && !children,
    retry: false,
    gcTime: 0,
    refetchInterval: 30000,
    queryFn: async ({ signal }) => {
      const meta = await read<Meta>(path, signal);
      try {
        const view = await read<View>(path + '/view?page=' + page, signal);
        return { meta, view };
      } catch (e) {
        if (e instanceof ApiError && e.status === 422 && page > 1) return { meta, view: null };
        throw e;
      }
    },
  });
  const unavailable = !valid || query.isError;
  const { meta, view } = query.data ?? {};
  const pdf = view?.renderMode === 'pdf_preview';
  const allowed = meta?.downloadAllowed && view?.downloadAllowed;
  return (
    <div className="shell plain public-shell">
      <PublicHeader onLogin={login} select={(lang) => {
        sessionStorage.setItem('naru.language', lang);
        setLanguage(lang);
      }} />
      <main id="main">
        {children ?? (unavailable ? (
          <div className="link-unavailable" role="alert">
            <Link2Off size={38} strokeWidth={1.5} />
            <h1>{t('public.gone')}</h1>
            <p>{t('public.ask')}</p>
          </div>
        ) : !meta ? (
          <Feedback text={t('loading')} />
        ) : (
          <article className="public-document">
            <div className="public-heading">
              <Icon item={{ kind: 'file', mimeType: meta.mimeType }} width={32} />
              <div>
                <h1>{meta.name}</h1>
                <p>
                  {size(meta.sizeBytes, language)}
                  <span>·</span>
                  <Eye size={15} />
                  {t(allowed ? 'public.viewOnly' : 'files.restricted')}
                </p>
              </div>
              {allowed && (
                <a
                  className="drive-btn primary"
                  referrerPolicy="no-referrer"
                  href={path + '/download'}
                >
                  <Download size={16} />
                  {t('transfer.download')}
                </a>
              )}
            </div>
            <section className="drive-preview" aria-label={t('public.viewOnly')}>
              {view ? (
                <PreviewBody view={view} name={meta.name} mimeType={meta.mimeType} />
              ) : (
                <p>{t('files.noPage')}</p>
              )}
              {(pdf || page > 1) && (
                <div className="page-controls">
                  <button
                    aria-label={t('files.prev')}
                    disabled={page === 1}
                    onClick={() => setPage(page - 1)}
                  >
                    <ChevronLeft size={18} />
                  </button>
                  {t('files.page', { n: page })}
                  <button
                    aria-label={t('files.next')}
                    disabled={!pdf}
                    onClick={() => setPage(page + 1)}
                  >
                    <ChevronRight size={18} />
                  </button>
                </div>
              )}
            </section>
          </article>
        ))}
      </main>
      <Footer />
    </div>
  );
}
