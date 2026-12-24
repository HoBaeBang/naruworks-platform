import { lazy, Suspense, useEffect, useRef, useState, type ComponentProps, type ReactNode } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { Link, useLocation, useNavigate } from 'react-router-dom';
import { ChevronDown, LogOut, Menu, Shield, UserRound, Boxes } from 'lucide-react';
import { ApiError, catalog, type Action, type Catalog, type Category, type Service, type Session } from './api';
import { isFormKey } from './publicLogin';
import { Brand, Feedback, LanguageSwitch, Modal } from './Common';

import { Profile, Settings } from './Profile';
import { Drive } from './drive/Drive';

const Admin = lazy(() => import('./Admin'));
const MemberForm = lazy(() => import('./docs/MemberForm'));
const Docs = lazy(() => import('./docs/Docs'));
function Disclosure({
  label,
  trigger,
  children,
  onOpen,
}: {
  label: string;
  trigger: ReactNode;
  children: ReactNode;
  onOpen?: () => void;
}) {
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (!open) return;
    function outside(event: Event) {
      if (!root.current?.contains(event.target as Node)) setOpen(false);
    }
    function escape(event: KeyboardEvent) {
      if (event.key === 'Escape') {
        setOpen(false);
        button.current?.focus();
      }
    }
    document.addEventListener('keydown', escape);
    document.addEventListener('pointerdown', outside);
    document.addEventListener('focusin', outside);
    return () => {
      document.removeEventListener('keydown', escape);
      document.removeEventListener('pointerdown', outside);
      document.removeEventListener('focusin', outside);
    };
  }, [open]);
  return (
    <div className="disclosure" ref={root}>
      <button
        className="trigger"
        ref={button}
        aria-label={label}
        aria-expanded={open}
        onClick={() => {
          if (!open) onOpen?.();
          setOpen(!open);
        }}
      >
        {trigger}
        <ChevronDown size={15} />
      </button>
      {open && (
        <div
          className="popover"
          onClick={(event) => {
            if ((event.target as Element).closest('a')) setOpen(false);
          }}
        >
          {children}
        </div>
      )}
    </div>
  );
}

type AccountProps = { session: Session; change: (action: Action) => void; busy: boolean };
function Account({ session, change, busy }: AccountProps) {
  const { t } = useTranslation();
  return (
    <Disclosure
      label={t('account')}
      trigger={
        <>
          <b className="avatar">{Array.from(session.effectiveName)[0]}</b>
          <span className="name">{session.effectiveName}</span>
        </>
      }
    >
      <div className="account-name">{session.effectiveName}</div>
      <Link to="/profile">
        <UserRound size={16} />
        {t('profile')}
      </Link>
      {session.isAdmin && (
        <Link to="/admin">
          <Shield size={16} />
          {t('admin')}
        </Link>
      )}
      <hr />
      <LanguageSwitch disabled={busy} select={(language) => change({ language })} />
      <div className="theme" role="group" aria-label={t('appearance')}>
        {(['system', 'light', 'dark'] as const).map((theme) => (
          <button
            key={theme}
            disabled={busy}
            aria-pressed={theme === session.theme}
            onClick={() => change({ theme })}
          >
            {t(theme)}
          </button>
        ))}
      </div>
      <hr />
      <button disabled={busy} onClick={() => change('logout')}>
        <LogOut size={16} />
        {t('logout')}
      </button>
    </Disclosure>
  );
}

function ServiceEntry({ service }: { service: Service }) {
  const { t, i18n } = useTranslation();
  const docs = service.slug === 'naru-docs';
  const drive = service.slug === 'drive';
  const content = (
    <>
      {docs ? (
        <img src="/brand/paperboat.svg" alt="" />
      ) : drive || service.slug === 'litpage' ? (
        <img src={drive ? '/brand/drive.svg' : '/brand/litpage.svg'} alt="" />
      ) : (
        <Boxes />
      )}
      <span>
        {drive ? t('drive') : docs && i18n.language === 'en' ? 'Naru Docs' : service.name}
      </span>
    </>
  );
  return drive || docs ? (
    <Link className="service" to={docs ? '/docs' : '/drive'}>
      {content}
    </Link>
  ) : (
    <button className="service" disabled>
      {content}
      <small>{t('preparing')}</small>
    </button>
  );
}

function CategoryName({ category }: { category: Category }) {
  const { t, i18n } = useTranslation();
  const label =
    i18n.language === 'en'
      ? ({ 문서: t('docs'), 저장소: t('storage') } as Record<string, string>)[category.name]
      : undefined;
  return <>{label ?? category.name}</>;
}
function CategoryLink({ category }: { category: Category }) {
  return (
    <Link to={'/?category=' + encodeURIComponent(category.id)}>
      <CategoryName category={category} />
    </Link>
  );
}

function Today() {
  const { i18n } = useTranslation();
  const [today, setToday] = useState(() => new Date());
  useEffect(() => {
    const timer = window.setInterval(() => setToday(new Date()), 60000);
    return () => clearInterval(timer);
  }, []);
  return (
    <p>
      {new Intl.DateTimeFormat(i18n.language === 'ko' ? 'ko-KR' : 'en-US', {
        month: 'long',
        day: 'numeric',
        weekday: 'long',
      }).format(today)}
    </p>
  );
}

// 숨김을 확인한 주소는 사용자가 다시 이동할 때까지 차단한다.
// 재노출 알림만으로 문서를 새로 열면 사용자 활동으로 잘못 기록된다.
function DocumentRoute({ visible, ...props }: ComponentProps<typeof Docs> & { visible: boolean }) {
  const { t } = useTranslation();
  const { key } = useLocation();
  const [denied, setDenied] = useState<string>();
  if (!visible && denied !== key) setDenied(key);
  if (visible && denied && denied !== key) setDenied(undefined);
  if (denied === key || !visible) return <Feedback text={t('denied')} />;
  return (
    <Suspense fallback={<Feedback text={t('loading')} />}>
      <Docs {...props} />
    </Suspense>
  );
}

export function Home({ session, change, busy, expire }: AccountProps & { expire: () => void }) {
  const { t } = useTranslation();
  const location = useLocation();
  const navigate = useNavigate();
  const [restore, setRestore] = useState(
    () => session.dataRestored && sessionStorage.getItem('naru.restoreSeen') !== 'yes',
  );
  const client = useQueryClient();
  const queryKey = ['catalog', session.sessionId];
  const query = useQuery({
    queryKey,
    queryFn: async ({ signal }) => {
      const cached = client.getQueryState<Catalog | null>(queryKey);
      // TanStack Query는 백그라운드 오류에도 isInvalidated를 설정한다.
      // 알림 경로가 실패해도 다음 주기에 전체 목록을 반복 요청하지 않는다.
      const manual = cached?.isInvalidated && !cached.error;
      const automatic = !manual && Boolean(cached?.dataUpdatedAt || cached?.errorUpdatedAt);
      try {
        return await catalog(session.sessionId, signal, manual ? undefined : cached?.data, automatic);
      } catch (error) {
        // 권한 거절은 빈 캐시로 확정한다. 이후 통신 오류로 이전 목록이 되살아나지 않는다.
        if (error instanceof ApiError && error.status === 403) return null;
        throw error;
      }
    },
    // 관리자 저장·메뉴 열기는 즉시 다시 읽고 자동 조회는 버전만 대조한다.
    refetchInterval: 2000,
    refetchIntervalInBackground: true,
    retry: false,
    gcTime: 0,
  });
  const unauthorized = query.error instanceof ApiError && query.error.status === 401;
  useEffect(() => {
    if (unauthorized) expire();
  }, [unauthorized, expire]);
  const forbidden = query.data === null;
  const unavailable = forbidden || unauthorized || (query.isError && !query.data);
  const services = unavailable ? [] : (query.data?.services ?? []);
  const categories =
    query.data?.categories.filter((c) => services.some((s) => s.categoryId === c.id)) ?? [];
  const selected = categories.find(
    (c) => c.id === new URLSearchParams(location.search).get('category'),
  );
  const visible = selected ? services.filter((s) => s.categoryId === selected.id) : services;
  const entries = visible.map((service) => <ServiceEntry key={service.id} service={service} />);
  const atHome = ['/', '/home'].includes(location.pathname);
  const atDrive = location.pathname === '/drive' || location.pathname === '/drive/';
  const docs = location.pathname.match(
    /^\/docs(?:\/([0-9a-f-]{36})(?:\/pages\/([0-9a-f-]{36}))?)?\/?$/i,
  );
  const showDrive = atDrive && services.some((s) => s.slug === 'drive');
  const denied = location.pathname.startsWith('/admin') && !session.isAdmin;
  useEffect(() => {
    if (denied) navigate('/', { replace: true });
  }, [denied, navigate]);
  return (
    <>
      <header>
        <Brand />
        <Disclosure
          label={t('switcher')}
          onOpen={() => void client.invalidateQueries({ queryKey })}
          trigger={
            <>
              <Menu className="compact" size={20} />
              <span className="wide">{t('switcher')}</span>
            </>
          }
        >
          <Link to="/">{t('all')}</Link>
          {services.map((s) => (
            <ServiceEntry key={s.id} service={s} />
          ))}
          {categories.length > 0 && (
            <>
              <hr />
              <strong>{t('category')}</strong>
              {categories.map((c) => (
                <CategoryLink key={c.id} category={c} />
              ))}
            </>
          )}
        </Disclosure>
        <Account session={session} change={change} busy={busy} />
      </header>
      <main id="main" className={showDrive ? 'drive-main' : undefined}>
        {session.isAdmin &&
        /^\/admin(?:\/(?:members|services|categories))?\/?$/.test(location.pathname) ? (
          <Suspense fallback={<Feedback text={t('loading')} />}>
            <Admin key={location.pathname} sessionId={session.sessionId} expire={expire} />
          </Suspense>
        ) : location.pathname === '/profile' ? (
          <Profile session={session} expire={expire} />
        ) : location.pathname === '/profile/settings' ? (
          <Settings scope={{ sessionId: session.sessionId, expire }} />
        ) : query.isPending ? (
          <Feedback text={t('loading')} />
        ) : unavailable ? (
          <Feedback
            text={t(forbidden ? 'denied' : 'catalogError')}
            retry={() => void query.refetch()}
          />
        ) : atHome ? (
          <section className="launcher">
            <Today />
            <h1>{t('greeting', { name: session.effectiveName })}</h1>
            {selected && (
              <div className="filter">
                <span>
                  <CategoryName category={selected} />
                </span>
                <Link to="/">{t('all')}</Link>
              </div>
            )}
            {entries.length ? (
              <div className="tiles">{entries}</div>
            ) : (
              <Feedback text={t('empty')} />
            )}
          </section>
        ) : location.pathname === '/docs/forms' ? (
          services.some((s) => s.slug === 'naru-docs') && isFormKey(location.hash.slice(1)) ? (
            <Suspense fallback={<Feedback text={t('loading')} />}>
              <MemberForm key={location.key} publication={location.hash.slice(1)} sessionId={session.sessionId} expire={expire} />
            </Suspense>
          ) : <Feedback text={t('denied')} />
        ) : docs ? (
          <DocumentRoute
            key={docs[1] ?? location.key}
            visible={services.some((s) => s.slug === 'naru-docs')}
            id={docs[1]}
            pageId={docs[2]?.toLowerCase()}
            sessionId={session.sessionId}
            expire={expire}
          />
        ) : showDrive ? (
          <Drive
            docsVisible={services.some((s) => s.slug === 'naru-docs')}
            key={location.search}
            sessionId={session.sessionId}
            expire={expire}
            services={services.map((service) => (
              <ServiceEntry key={service.id} service={service} />
            ))}
          />
        ) : (
          <section className="feedback">
            <h1>{t('notFound')}</h1>
            <Link className="action" to="/">
              {t('back')}
            </Link>
          </section>
        )}
      </main>
      {restore && atHome && (
        <Modal
          title={t('restored')}
          close={() => {
            sessionStorage.setItem('naru.restoreSeen', 'yes');
            setRestore(false);
          }}
        >
          <p>{t('restoreText')}</p>
        </Modal>
      )}
    </>
  );
}
