import { BookOpen, Clock3, FileText, Folder, Search, Star } from 'lucide-react';
import { Link } from 'react-router-dom';
import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { useIsFetching, useQueryClient } from '@tanstack/react-query';
import { get, type Session } from '../api';
import { DocumentSearch } from './DocumentSearch';
import './home.css';

export type HomeDocument = { id: string; title: string; favorite: boolean };
export type Home = { sessionId: string; firstVisit: boolean; documents: HomeDocument[] };

type Props = {
  data: Home;
  copy?: string;
  setCopy: (copyId?: string) => void;
  folder: string;
  busy: boolean;
  start: (copyId?: string) => void;
  changeFolder: (copyId?: string) => void;
  favorite: (doc: HomeDocument) => void;
  resetError: () => void;
};

// 다른 탭에서 공유를 회수한 뒤 도착한 목록은 표시하지 않는다.
// 조회 중이거나 로그인한 회원과 응답의 세션이 다르면 이전 제목도 숨긴다.
function useVerifiedHome(data: Home) {
  const client = useQueryClient();
  const sessionId = client.getQueryData<Session>(['session'])?.sessionId;
  const queryKey = ['docs-home', sessionId];
  const refreshing = useIsFetching({ queryKey });
  const updatedAt = client.getQueryState(queryKey)?.dataUpdatedAt;
  const [checked, setChecked] = useState<{ updatedAt?: number; current: Home | null }>();
  const valid = sessionId && data.sessionId === sessionId;
  useEffect(() => {
    if (!valid || !data.documents.length || refreshing) return;
    const controller = new AbortController();
    const signal = AbortSignal.any([controller.signal, AbortSignal.timeout(5000)]);
    get<Home>('/docs/home', signal).then(current => {
      if (!signal.aborted) setChecked({ updatedAt, current: current.sessionId === sessionId ? current : null });
    }).catch(() => {
      if (!controller.signal.aborted) setChecked({ updatedAt, current: null });
    });
    return () => controller.abort();
  }, [data, sessionId, valid, refreshing, updatedAt]);
  if (!valid) return null;
  if (refreshing) return undefined;
  if (!data.documents.length) return data;
  return checked && checked.updatedAt === updatedAt ? checked.current : undefined;
}

export function DocsHome({
  data,
  copy,
  setCopy,
  folder,
  busy,
  start,
  changeFolder,
  favorite,
  resetError,
}: Props) {
  const { i18n } = useTranslation();
  const label = (ko: string, en: string) => (i18n.language === 'en' ? en : ko);
  const [skip, setSkip] = useState(false);
  const [tab, setTab] = useState('recent');
  const stars = tab === 'stars';
  const current = useVerifiedHome(data);
  if (current === null) return (
    <section className="docs-home">
      <p role="status">{label('로그인 상태를 확인해 주세요.', 'Check your sign-in status.')}</p>
    </section>
  );
  const documents = !current ? [] : stars
    ? current.documents.filter((doc) => doc.favorite)
    : current.documents.slice(0, 8);
  const title = label('나루닥스 시작하기', 'Getting started with Naru Docs');
  return (
    <section className="docs-home">
      <div className="doc-brand">
        <FileText size={19} />
        {label('나루닥스', 'Naru Docs')}
      </div>
      {(data.firstVisit && !skip) || copy ? (
        <div className="docs-welcome">
          <h1>{title}</h1>
          <p>
            {copy
              ? label(
                  '예제와 사용법이 담긴 새 사본을 만듭니다. 기존 문서는 그대로 유지됩니다.',
                  'Create a fresh guide with examples. Your previous documents stay unchanged.',
                )
              : label(
                  '첫 문서에서 직접 글을 쓰고 업무를 정리해 보세요. 저장할 폴더를 확인하면 바로 열립니다.',
                  'Try writing and organizing tasks in your first document. Confirm its folder to open it.',
                )}
          </p>
          <div className="docs-confirm">
            <button className="drive-btn" disabled={busy} onClick={() => changeFolder(copy)}>
              <Folder size={17} />
              <span>{folder}</span>
              {label('변경', 'Change')}
            </button>
            <button className="drive-btn primary" disabled={busy} onClick={() => start(copy)}>
              {copy
                ? label('새 사본 만들기', 'Create a copy')
                : label('이 폴더에 만들고 열기', 'Create here and open')}
            </button>
            <button
              className="drive-btn"
              disabled={busy}
              onClick={() => {
                setSkip(true);
                setCopy(undefined);
                resetError();
              }}
            >
              {label('취소', 'Cancel')}
            </button>
          </div>
        </div>
      ) : (
        <>
          <div className="docs-switch">
            <button aria-pressed={tab === 'recent'} onClick={() => setTab('recent')}>
              <Clock3 size={16} />
              {label('최근 문서', 'Recent documents')}
            </button>
            <button aria-pressed={stars} onClick={() => setTab('stars')}>
              <Star size={16} />
              {label('즐겨찾기', 'Favorites')}
            </button>
            <button aria-pressed={tab === 'search'} onClick={() => setTab('search')}>
              <Search size={16} />
              {label('문서 검색', 'Search documents')}
            </button>
            <button
              disabled={busy}
              onClick={() => {
                resetError();
                setCopy(crypto.randomUUID());
              }}
            >
              <BookOpen size={16} />
              {label('도움말', 'Help')} · {title}
            </button>
          </div>
          {tab === 'search' ? (
            <DocumentSearch key={data.sessionId} sessionId={data.sessionId} />
          ) : !current ? (
            <p role="status">{label('권한 확인 중…', 'Checking access…')}</p>
          ) : (
            <div className="docs-recents">
              {!documents.length && (
                <p>
                  {stars
                    ? label(
                        '최근 문서의 별을 누르면 여기에 표시됩니다.',
                        'Star a recent document to add it here.',
                      )
                    : label('아직 열어 본 문서가 없습니다.', 'No recent documents.')}
                </p>
              )}
              {documents.map((doc) => (
                <div key={doc.id}>
                  <Link to={'/docs/' + doc.id}>
                    <FileText size={16} />
                    <span>{doc.title}</span>
                  </Link>
                  <button
                    disabled={busy}
                    aria-label={doc.title + label(' 즐겨찾기', ' favorite')}
                    aria-pressed={doc.favorite}
                    onClick={() => favorite(doc)}
                  >
                    <Star size={17} fill={doc.favorite ? 'currentColor' : 'none'} />
                  </button>
                </div>
              ))}
            </div>
          )}
        </>
      )}
    </section>
  );
}
