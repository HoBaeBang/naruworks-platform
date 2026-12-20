import { useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Search } from 'lucide-react';
import './pageSearch.css';

type Hit = {
  documentId: string;
  pageId: string | null;
  title: string;
  path: string[];
  kind: 'document' | 'page' | 'database' | 'row';
};
type Matches = { items: Hit[]; more: boolean; sessionId: string };
type Props = {
  sessionId: string;
  documentId?: string;
  pageId?: string;
  backlinks?: boolean;
  revision?: string;
  checking?: boolean;
};
type SessionGuard = { invalidate: (invalid: true) => void };
type Request = SessionGuard & { sessionId: string; body: string; current?: string };

// 검색어와 결과는 쿼리 캐시·주소·저장소에 남기지 않는다. 조건이 바뀌면 결과 컴포넌트도 교체한다.
function Results({ sessionId, body, invalidate, current }: Request) {
  const { i18n, t } = useTranslation();
  const en = i18n.language === 'en';
  const [result, setResult] = useState<Matches | null>();
  useEffect(() => {
    let controller: AbortController | undefined;
    let timer: number;
    let previous = '';
    function cancel() {
      window.clearTimeout(timer);
      controller?.abort();
    }
    async function refresh() {
      cancel();
      if (document.hidden) return;
      controller = new AbortController();
      const request = controller.signal;
      const signal = AbortSignal.any([request, AbortSignal.timeout(5000)]);
      async function load() {
        const response = await fetch('/api/v1/docs/search', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          cache: 'no-store',
          body,
          signal,
        });
        if (response.status === 401) {
          signal.throwIfAborted();
          invalidate(true);
          return;
        }
        if (!response.ok) throw new Error();
        const data: Matches = await response.json();
        signal.throwIfAborted();
        if (data.sessionId !== sessionId) {
          invalidate(true);
          return;
        }
        return data;
      }
      try {
        let data = await load();
        if (!data) return;
        // 새 제목을 표시하기 전에 다시 조회한다. 지연 중 공유·행 제한이 바뀌면 최신 결과만 쓴다.
        if (data.items.length && JSON.stringify(data.items) !== previous) {
          setResult(undefined);
          data = await load();
          if (!data) return;
        }
        previous = JSON.stringify(data.items);
        setResult(data);
      } catch {
        if (!request.aborted) {
          previous = '';
          setResult(null);
        }
      }
      if (!request.aborted) timer = window.setTimeout(refresh, 5000);
    }
    function recheck() {
      previous = '';
      setResult(undefined);
      void refresh();
    }
    timer = window.setTimeout(refresh, 280);
    document.addEventListener('visibilitychange', recheck);
    window.addEventListener('focus', recheck);
    window.addEventListener('pageshow', recheck);
    window.addEventListener('pagehide', cancel);
    return () => {
      cancel();
      document.removeEventListener('visibilitychange', recheck);
      window.removeEventListener('focus', recheck);
      window.removeEventListener('pageshow', recheck);
      window.removeEventListener('pagehide', cancel);
    };
  }, [body, sessionId, invalidate]);

  const kinds = {
    document: en ? 'Document' : '문서',
    page: t('files.subpage'),
    database: t('files.database'),
    row: t('files.row'),
  };
  const count = result?.items.length;
  return (
    <>
      <p role="status">
        {result === undefined ? t('loading')
          : !result ? (en ? 'Could not verify access. Retrying…' : '권한을 확인하지 못했습니다. 다시 확인 중입니다.')
          : result.more ? (en ? 'First 50 matches. Narrow your search.' : '상위 50건입니다. 조건을 좁혀 주세요.')
          : !count ? (en ? 'No matches' : '검색 결과 없음')
          : en ? count + (count === 1 ? ' match' : ' matches') : count + '건'}
      </p>
      <ul className="page-matches">
        {result?.items.map(hit => (
          <li key={hit.documentId + '/' + hit.pageId}>
            <a data-page-link="" aria-current={current === (hit.pageId ?? hit.documentId) ? 'page' : undefined} href={'/docs/' + hit.documentId + (hit.pageId ? '/pages/' + hit.pageId : '')}>
              <small>{kinds[hit.kind]}</small>
              <span>{hit.title}</span>
              {hit.path.length > 0 && <small>{hit.path.join(' › ')}</small>}
            </a>
          </li>
        ))}
      </ul>
    </>
  );
}

export function DocumentSearch(props: Props) {
  const { i18n } = useTranslation();
  const [invalid, invalidate] = useState(false);
  // 다른 세션으로 검색어를 재전송하지 않도록 입력과 필터, 갱신 타이머까지 함께 폐기한다.
  if (invalid) return (
    <p role="status">
      {i18n.language === 'en' ? 'Check your sign-in status.' : '로그인 상태를 확인해 주세요.'}
    </p>
  );
  return <SearchFields {...props} invalidate={invalidate} />;
}

function SearchFields({ sessionId, documentId, pageId, backlinks, revision, checking, invalidate }: Props & SessionGuard) {
  const { i18n, t } = useTranslation();
  const en = i18n.language === 'en';
  const [scope, setScope] = useState(documentId ? 'body' : 'all');
  const [term, setTerm] = useState('');
  const [kind, setKind] = useState('');
  const [composing, setComposing] = useState(false);
  const query = term.trim().normalize('NFC');
  const area = useRef<HTMLDivElement>(null);
  const body = JSON.stringify({ documentId, query, kind: kind || undefined, scope: backlinks ? 'backlinks' : scope });
  const label = documentId ? (en ? 'Search document body' : '현재 문서 본문 검색') : (en ? 'Search accessible documents' : '열람 가능한 문서 검색');
  return (
    <div className="document-search" ref={area} role="search" aria-label={backlinks ? (en ? 'Backlinks' : '역링크') : label}>
      <p>{backlinks
        ? en ? 'Pages that mention this document.' : '이 문서를 멘션한 페이지입니다.'
        : documentId
          ? en ? 'Body text and simple tables in this document, including subpages.' : '현재 문서와 하위 페이지의 본문·일반 표를 검색합니다.'
          : en ? 'Search documents you can open. Database values are excluded.' : '열 수 있는 문서를 검색합니다. DB 속성값은 제외합니다.'}</p>
      <div className="page-filter">
        {!backlinks && (
          <label>
            <Search aria-hidden size={15} />
            <input
              type="search"
              autoComplete="off"
              spellCheck={false}
              maxLength={200}
              aria-label={label}
              placeholder={documentId ? (en ? 'Search body' : '본문 검색') : label}
              value={term}
              onChange={event => setTerm(event.target.value)}
              onCompositionStart={() => setComposing(true)}
              onCompositionEnd={() => setComposing(false)}
              onKeyDown={event => {
                if (event.nativeEvent.isComposing || event.keyCode === 229) return;
                if (event.key === 'Escape' && (term || kind)) {
                  event.preventDefault();
                  setKind('');
                  setTerm('');
                }
                const first = area.current?.querySelector('a');
                if (event.key === 'ArrowDown' && first) {
                  event.preventDefault();
                  first.focus();
                }
              }}
            />
          </label>
        )}
        {!documentId && (
          <select aria-label={en ? 'Search in' : '검색 범위'} value={scope} onChange={e => setScope(e.target.value)}>
            <option value="all">{en ? 'Titles and body' : '제목과 본문'}</option>
            <option value="title">{en ? 'Titles' : '제목'}</option>
            <option value="body">{en ? 'Body' : '본문'}</option>
          </select>
        )}
        <select aria-label={en ? 'Result type' : '결과 종류'} value={kind} onChange={e => setKind(e.target.value)}>
          <option value="">{en ? 'All types' : '전체 종류'}</option>
          <option value="document">{en ? 'Document' : '문서'}</option>
          <option value="page">{t('files.subpage')}</option>
          <option value="database">{t('files.database')}</option>
          <option value="row">{t('files.row')}</option>
        </select>
      </div>
      {checking ? <p role="status">{t('loading')}</p> :
        !composing && (query || backlinks) && (
          <Results current={pageId ?? documentId} key={[sessionId, revision, body].join('/')} sessionId={sessionId} body={body} invalidate={invalidate} />
        )}
    </div>
  );
}
