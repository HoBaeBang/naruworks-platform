import { useEffect, useState } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from 'react-i18next';
import { ChartNoAxesColumn, RefreshCw } from 'lucide-react';
import { ApiError, get } from '../api';
import { Modal } from '../Common';
import type { Scope } from '../drive/model';
import './readership.css';

type Counts = {
  eligible: number;
  last24Hours: number;
  last7Days: number;
  last30Days: number;
};
type Props = { documentId: string; scope: Scope };

export function ReadershipButton(props: Props) {
  const [open, setOpen] = useState(false);
  const { i18n } = useTranslation();
  const title = i18n.language === 'en' ? 'Document readership' : '문서 조회 분석';
  return (
    <>
      <button
        type="button"
        className="readership-open"
        aria-haspopup="dialog"
        onClick={() => setOpen(true)}
      >
        <ChartNoAxesColumn size={17} aria-hidden />
        {title}
      </button>
      {open &&
        createPortal(
          <Modal title={title} close={() => setOpen(false)}>
            <Readership {...props} />
          </Modal>,
          document.body,
        )}
    </>
  );
}

function Readership({ documentId, scope: { sessionId, expire } }: Props) {
  const [counts, show] = useState<Counts | null>();
  const [attempt, retry] = useState(0);
  const { t, i18n } = useTranslation();
  const en = i18n.language === 'en';
  const reload = () => retry((n) => n + 1);
  useEffect(() => {
    const path = '/docs/documents/' + documentId + '/readership';
    let last: Counts | undefined;
    let controller: AbortController;
    let timer: number;
    const stop = () => {
      controller?.abort();
      clearTimeout(timer);
    };
    async function read(cancel: AbortSignal) {
      const signal = AbortSignal.any([cancel, AbortSignal.timeout(8000)]);
      try {
        const initial = await get<Counts>(path, signal);
        // 처음 표시하거나 인원이 달라지면 늦은 응답 사이의 공유 회수·재부여도 다시 반영한다.
        const changed =
          !last ||
          last.eligible !== initial.eligible ||
          last.last24Hours !== initial.last24Hours ||
          last.last7Days !== initial.last7Days ||
          last.last30Days !== initial.last30Days;
        const data = changed ? await get<Counts>(path, signal) : initial;
        // 통계 응답에는 식별자가 없다. 지연 중 다른 탭에서 바뀐 세션도 표시 전에 확인한다.
        const current = await get<{ sessionId: string }>('/catalog/revision', signal);
        signal.throwIfAborted();
        if (current.sessionId !== sessionId) throw new ApiError(401, 'SESSION_CHANGED');
        last = data;
        show(data);
        timer = window.setTimeout(() => read(cancel), 10000);
      } catch (error) {
        if (cancel.aborted) return;
        show(null);
        if (error instanceof ApiError && error.status === 401) expire();
      }
    }
    function resume() {
      stop();
      last = undefined;
      show(undefined);
      if (document.hidden) return;
      controller = new AbortController();
      timer = window.setTimeout(() => read(controller.signal), 0);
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
  }, [documentId, sessionId, expire, attempt]);

  return (
    <div className="readership">
      <div className="readership-summary">
        <span>
          {en ? 'Members who can open the original document' : '현재 원문을 열 수 있는 공유 회원'}
        </span>
        {counts && (
          <strong>
            {counts.eligible.toLocaleString(i18n.language)}
            {!en && '명'}
          </strong>
        )}
        <button
          type="button"
          onClick={reload}
          aria-label={en ? 'Refresh readership' : '조회 분석 새로고침'}
        >
          <RefreshCw size={17} aria-hidden />
        </button>
      </div>
      {!counts ? (
        <div role="status">
          {counts === null ? (
            <>
              <p>{en ? 'Could not load readership.' : '조회 분석을 불러올 수 없습니다.'}</p>
              <button type="button" onClick={reload}>
                {t('retry')}
              </button>
            </>
          ) : (
            t('loading')
          )}
        </div>
      ) : !counts.eligible ? (
        <p role="status">
          {en
            ? 'No shared members can currently open the original document.'
            : '현재 원문을 열 수 있는 공유 회원이 없습니다.'}
        </p>
      ) : (
        <div aria-live="polite">
          <h3>{en ? 'Members who opened the original document' : '원문을 연 회원 수'}</h3>
          <dl>
            <Period
              name={en ? 'Last 24 hours' : '최근 24시간'}
              value={counts.last24Hours}
              total={counts.eligible}
            />
            <Period
              name={en ? 'Last 7 days' : '최근 7일'}
              value={counts.last7Days}
              total={counts.eligible}
            />
            <Period
              name={en ? 'Last 30 days' : '최근 30일'}
              value={counts.last30Days}
              total={counts.eligible}
            />
          </dl>
        </div>
      )}
      <p className="readership-note">
        {en
          ? 'The owner and screen-only views are excluded. Each member counts once per period based on when they last opened the document since sharing began. The periods overlap.'
          : '소유자와 화면용 보기만 이용한 경우는 제외합니다. 현재 공유가 시작된 뒤 여러 번 열어도 회원별 마지막 열기만 반영합니다. 각 기간은 서로 겹칩니다.'}
      </p>
    </div>
  );
}

function Period({ name, value, total }: { name: string; value: number; total: number }) {
  const { i18n } = useTranslation();
  return (
    <div>
      <dt>{name}</dt>
      <dd>
        {value.toLocaleString(i18n.language)}
        {i18n.language !== 'en' && '명'}
      </dd>
      <dd aria-hidden className="readership-bar">
        <span style={{ width: (value / total) * 100 + '%' }} />
      </dd>
    </div>
  );
}
