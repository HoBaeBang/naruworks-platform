import { useLayoutEffect, useRef, useState, type MouseEventHandler, type ReactNode } from 'react';
import { useQuery } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { Link } from 'react-router-dom';
import { X } from 'lucide-react';
import { legal, type Language, type LegalKind } from './api';

export function Brand({
  to = '/',
  onClick,
}: {
  to?: string;
  onClick?: MouseEventHandler<HTMLAnchorElement>;
}) {
  const { t } = useTranslation();
  return (
    <Link className="brand" to={to} onClick={onClick} aria-label={`NaruWorks ${t('home')}`}>
      <img src="/brand/paperboat.svg" alt="" />
      NaruWorks
    </Link>
  );
}

export function LanguageSwitch({
  select,
  disabled,
}: {
  select: (lang: Language) => void;
  disabled?: boolean;
}) {
  const { t, i18n } = useTranslation();
  return (
    <div className="languages" role="group" aria-label={t('language')}>
      <button
        type="button"
        lang="ko"
        disabled={disabled}
        aria-pressed={i18n.language === 'ko'}
        onClick={() => select('ko')}
      >
        한국어
      </button>
      <span aria-hidden="true">/</span>
      <button
        type="button"
        lang="en"
        disabled={disabled}
        aria-pressed={i18n.language === 'en'}
        onClick={() => select('en')}
      >
        EN
      </button>
    </div>
  );
}

export function Feedback({ text, retry }: { text: string; retry?: () => void }) {
  const { t } = useTranslation();
  return (
    <div className="feedback" role={retry ? 'alert' : 'status'}>
      <p>{text}</p>
      {retry && (
        <button className="action" onClick={retry}>
          {t('retry')}
        </button>
      )}
    </div>
  );
}

export function Modal({
  title,
  close,
  children,
}: {
  title: string;
  close: () => void;
  children: ReactNode;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const { t } = useTranslation();
  useLayoutEffect(() => {
    const node = ref.current!;
    node.showModal();
    // 브라우저가 호출 요소에 초점을 돌려주도록 DOM에서 제거하기 전에 닫는다.
    return () => node.close();
  }, []);
  return (
    <dialog
      aria-label={title}
      ref={ref}
      onCancel={(event) => {
        event.preventDefault();
        close();
      }}
    >
      <div className="dialog-heading">
        <h2>{title}</h2>
        <button onClick={close} aria-label={t('close')}>
          <X size={20} />
        </button>
      </div>
      {children}
    </dialog>
  );
}

export function DocumentContent({ kind }: { kind: LegalKind }) {
  const { t, i18n } = useTranslation();
  const query = useQuery({
    queryKey: ['legal', kind, i18n.language],
    queryFn: ({ signal }) => legal(kind, i18n.language, signal),
    retry: false,
  });
  if (query.isPending) return <Feedback text={t('loading')} />;
  if (query.isError) return <Feedback text={t('offline')} retry={() => void query.refetch()} />;
  // 현재 응답은 제목 한 줄과 문단으로 구성된다. HTML을 삽입하지 않는다.
  const [first, ...rest] = query.data.bodyMarkdown.trim().split(/\n\s*\n/);
  const heading = first.startsWith('# ') ? first.slice(2) : query.data.title;
  const paragraphs = first.startsWith('# ') ? rest : [first, ...rest];
  return (
    <article>
      {(kind !== 'licenses' || heading !== t('licenses')) && <h1>{heading}</h1>}
      {paragraphs.map((line, i) => (
        <p key={i}>{line}</p>
      ))}
    </article>
  );
}

const contact = import.meta.env.VITE_SUPPORT_EMAIL?.trim();
export function Footer() {
  const { t, i18n } = useTranslation();
  const [popup, setPopup] = useState<'contact' | 'licenses' | null>(null);
  return (
    <footer>
      {(['terms', 'privacy'] as const).map((doc) => (
        <a
          key={doc}
          href={`/legal/${doc}?lang=${i18n.language}`}
          target="_blank"
          rel="noopener noreferrer"
          title={t('newTab')}
        >
          {t(doc)}
        </a>
      ))}
      {contact ? (
        <a href={`mailto:${contact}`}>
          {t('contact')} · {contact}
        </a>
      ) : (
        <button onClick={() => setPopup('contact')}>{t('contact')}</button>
      )}
      <button onClick={() => setPopup('licenses')}>{t('licenses')}</button>
      <span>Dev. Aslan0</span>
      {popup && (
        <Modal title={t(popup)} close={() => setPopup(null)}>
          {popup === 'licenses' ? <DocumentContent kind="licenses" /> : <p>{t('noContact')}</p>}
        </Modal>
      )}
    </footer>
  );
}
