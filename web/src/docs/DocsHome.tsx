import { BookOpen, Clock3, FileText, Folder, Star } from 'lucide-react';
import { Link } from 'react-router-dom';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import './home.css';

export type HomeDocument = { id: string; title: string; favorite: boolean };
export type Home = { firstVisit: boolean; documents: HomeDocument[] };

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
  const [stars, setStars] = useState(false);
  const documents = stars
    ? data.documents.filter((doc) => doc.favorite)
    : data.documents.slice(0, 8);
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
            <button aria-pressed={!stars} onClick={() => setStars(false)}>
              <Clock3 size={16} />
              {label('최근 문서', 'Recent documents')}
            </button>
            <button aria-pressed={stars} onClick={() => setStars(true)}>
              <Star size={16} />
              {label('즐겨찾기', 'Favorites')}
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
        </>
      )}
    </section>
  );
}
