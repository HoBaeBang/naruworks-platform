import { useLayoutEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Eye, Link2Off } from 'lucide-react';
import { Footer, LanguageSwitch } from '../Common';
import { PublicHeader } from '../PublicViewer';
import { deviceLanguage } from '../i18n';
import { isPublicKey } from '../publicLogin';
import type { Language } from '../api';
import './public-reading.css';

export type ReadingText = { title: string; lines: string[] };

export default function GuestReading({ linkKey }: { linkKey: string }) {
  const { t, i18n } = useTranslation();
  const [language, select] = useState<Language>(deviceLanguage);
  const [data, show] = useState<ReadingText | null>();
  const [attempt, retry] = useState(0);
  useLayoutEffect(() => {
    document.title = 'NaruWorks';
    document.documentElement.lang = language;
    void i18n.changeLanguage(language);
    const theme = localStorage.getItem('naru.theme');
    document.documentElement.dataset.theme =
      theme === 'dark' || (theme !== 'light' && matchMedia('(prefers-color-scheme: dark)').matches)
        ? 'dark'
        : 'light';
  }, [i18n, language]);
  useLayoutEffect(() => {
    let timer: number;
    let controller: AbortController;
    async function refresh(cancel: AbortSignal, first: boolean) {
      const signal = AbortSignal.any([cancel, AbortSignal.timeout(5000)]);
      const request = async (method: 'GET' | 'HEAD') => {
        const result = await fetch('/api/v1/public/reading', {
          method,
          signal,
          headers: { 'X-Reading-Link': linkKey },
          credentials: 'omit',
          cache: 'no-store',
          redirect: 'error',
          referrerPolicy: 'no-referrer',
        });
        if (!result.ok) throw new Error();
        return result;
      };
      try {
        const body: ReadingText | undefined = first
          ? await (await request('GET')).json()
          : undefined;
        // 본문이 늦게 도착했을 때도 권한을 다시 확인한 뒤에만 화면에 올린다.
        await request('HEAD');
        signal.throwIfAborted();
        if (body) show(body);
        timer = window.setTimeout(() => refresh(cancel, false), 4000);
      } catch {
        if (!cancel.aborted) show(null);
      }
    }
    function stop() {
      clearTimeout(timer);
      controller?.abort();
    }
    function resume() {
      stop();
      show(undefined);
      if (document.hidden) return;
      if (!isPublicKey(linkKey)) {
        show(null);
        return;
      }
      controller = new AbortController();
      timer = window.setTimeout(() => refresh(controller.signal, true), 0);
    }
    resume();
    document.addEventListener('visibilitychange', resume);
    window.addEventListener('focus', resume);
    window.addEventListener('pagehide', stop);
    window.addEventListener('pageshow', resume);
    return () => {
      stop();
      document.removeEventListener('visibilitychange', resume);
      window.removeEventListener('focus', resume);
      window.removeEventListener('pagehide', stop);
      window.removeEventListener('pageshow', resume);
    };
  }, [linkKey, attempt]);
  return (
    <div className="shell plain public-shell guest-reading">
      {data && <PublicHeader select={select} />}
      <main id="main">
        {data ? (
          <article>
            <span>
              <Eye size={16} aria-hidden />
              {t('public.viewOnly')}
            </span>
            <h1>{data.title}</h1>
            {data.lines.map((text, i) => (
              <p key={i}>{text}</p>
            ))}
          </article>
        ) : (
          <div role="status">
            {data === null ? (
              <>
                <LanguageSwitch select={select} />
                <Link2Off aria-hidden size={28} />
                <h1>{t('public.gone')}</h1>
                <p>{t('public.ask')}</p>
                <button type="button" onClick={() => retry((n) => n + 1)}>
                  {t('retry')}
                </button>
              </>
            ) : (
              t('loading')
            )}
          </div>
        )}
      </main>
      <Footer />
    </div>
  );
}
