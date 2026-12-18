import { useLayoutEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { ApiError, get } from '../api';
import { Feedback } from '../Common';
import type { Scope } from './model';

type Reading = {
  sessionId: string;
  revision: string;
  remainingMs: number | null;
  text: { title: string; lines: string[] } | null;
};

export function DocumentView({
  retained,
  documentId,
  scope: { sessionId, expire },
}: {
  retained: boolean;
  documentId: string;
  scope: Scope;
}) {
  const { t } = useTranslation();
  const [data, show] = useState<Reading | null>();
  const [attempt, retry] = useState(0);

  useLayoutEffect(() => {
    const path = '/docs/documents/' + documentId + (retained ? '/retained-view' : '/screen-view');
    let timer: number;
    let deadline: number;
    let controller: AbortController;

    function cancelRequests() {
      controller?.abort();
      clearTimeout(timer);
      clearTimeout(deadline);
    }
    function stop() {
      cancelRequests();
      show(undefined);
    }
    function block() {
      cancelRequests();
      show(null);
    }
    async function read(cancel: AbortSignal, previous?: Reading) {
      const signal = AbortSignal.any([cancel, AbortSignal.timeout(5000)]);
      try {
        const view = previous ?? (await get<Reading>(path, signal));
        // 지연된 응답이 이전 공유나 세션에서 왔다면 본문을 한 번도 표시하지 않는다.
        const start = performance.now();
        const current = await get<Reading>(path + '?check=true', signal);
        signal.throwIfAborted();
        if (view.sessionId !== sessionId || current.sessionId !== sessionId) {
          block();
          expire();
          return;
        }
        const remaining = retained
          ? (current.remainingMs ?? 0) - (performance.now() - start)
          : 9000;
        if (current.revision !== view.revision || remaining <= 0) {
          block();
          return;
        }
        show(view);
        clearTimeout(deadline);
        // 30일은 브라우저 타이머의 정수 범위를 넘는다. 다음 확인 실패도 차단한다.
        deadline = window.setTimeout(block, Math.min(remaining, 9000));
        timer = window.setTimeout(() => read(cancel, view), 4000);
      } catch (error) {
        if (cancel.aborted) return;
        block();
        if (error instanceof ApiError && error.status === 401) expire();
      }
    }
    function resume() {
      stop();
      if (document.hidden) return;
      controller = new AbortController();
      timer = window.setTimeout(() => read(controller.signal), 0);
    }
    resume();
    document.addEventListener('visibilitychange', resume);
    window.addEventListener('pagehide', stop);
    window.addEventListener('pageshow', resume);
    window.addEventListener('focus', resume);
    return () => {
      cancelRequests();
      document.removeEventListener('visibilitychange', resume);
      window.removeEventListener('pagehide', stop);
      window.removeEventListener('pageshow', resume);
      window.removeEventListener('focus', resume);
    };
  }, [documentId, sessionId, expire, attempt, retained]);

  return (
    <div className="shared-view">
      {data === undefined ? (
        <Feedback text={t('loading')} />
      ) : data === null ? (
        <Feedback
          text={t(retained ? 'share.retainedDenied' : 'share.screenDenied')}
          retry={() => retry(attempt + 1)}
        />
      ) : (
        <>
          <p>{t(retained ? 'share.retained' : 'share.screen')}</p>
          {data.text ? (
            <article className="retained-text" aria-label={t('share.body')} tabIndex={0}>
              <h3>{data.text.title}</h3>
              {data.text.lines.map((line, index) => (
                <p key={index}>{line}</p>
              ))}
            </article>
          ) : (
            <p role="status">{t('share.retainedEmpty')}</p>
          )}
        </>
      )}
    </div>
  );
}
