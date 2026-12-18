import { useRef, useState, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { Database, FileText, Rows3, Search } from 'lucide-react';
import type { Page } from './editor';

type Kind = 'page' | 'database' | 'row';
type Match = { page: Page; title: string; path: string; kind: Kind };
const icons = { page: FileText, database: Database, row: Rows3 };
const normalize = (value: string) => value.trim().normalize('NFC').toLowerCase();

// 필터는 이미 열 수 있는 트리를 화면 순서로 순회한다. 보관함이나 원래 행 번호는 읽지 않는다.
function findPages(root: Page, branches: Map<string, Page[]>, query: string, kind: string) {
  const matches: Match[] = [];
  function visit(parent: Page, path: string) {
    const pages = branches.get(parent.id);
    if (!pages) return;
    const counts = new Map<string, number>();
    const seen = new Map<string, number>();
    for (const page of pages) {
      const key = normalize(page.title);
      counts.set(key, (counts.get(key) ?? 0) + 1);
    }
    for (const page of pages) {
      const key = normalize(page.title);
      const order = (seen.get(key) ?? 0) + 1;
      seen.set(key, order);
      const title = counts.get(key)! > 1 ? page.title + ' (' + order + ')' : page.title;
      const type = page.rowId ? 'row' : page.titlePropertyId ? 'database' : 'page';
      if ((!kind || type === kind) && key.includes(query)) {
        matches.push({ page, title, path, kind: type });
      }
      visit(page, path + ' › ' + title);
    }
  }
  visit(root, root.title);
  return matches;
}

type Props = {
  root: Page;
  branches: Map<string, Page[]>;
  current: Page;
  href: (page: Page) => string;
  checking: boolean;
  children: ReactNode;
};

export function PageFilter({ root, branches, current, href, checking, children }: Props) {
  const { i18n, t } = useTranslation();
  const en = i18n.language === 'en';
  const [term, setTerm] = useState('');
  const [kind, setKind] = useState('');
  const input = useRef<HTMLInputElement>(null);
  const results = useRef<HTMLUListElement>(null);
  const query = normalize(term);
  const active = Boolean(query || kind);
  const matches = active && !checking ? findPages(root, branches, query, kind) : [];
  const reset = () => {
    setKind('');
    setTerm('');
    input.current?.focus();
  };
  const search = en ? 'Search titles in tree' : '트리에서 제목 검색';
  return (
    <>
      <div className="page-filter" role="search" aria-label={en ? 'Page navigation' : '페이지 탐색'}>
        <label>
          <Search aria-hidden size={15} />
          <input
            ref={input}
            type="search"
            autoComplete="off"
            spellCheck={false}
            aria-label={search}
            placeholder={en ? 'Search titles' : '제목 검색'}
            value={term}
            onChange={(event) => setTerm(event.target.value)}
            onKeyDown={(event) => {
              if (event.nativeEvent.isComposing || event.keyCode === 229) return;
              if (event.key === 'Escape' && (term || kind)) {
                event.preventDefault();
                reset();
              }
              if (event.key === 'ArrowDown' && matches.length) {
                event.preventDefault();
                results.current?.querySelector('a')?.focus();
              }
            }}
          />
        </label>
        <select
          aria-label={en ? 'Subpage type' : '하위 문서 종류'}
          value={kind}
          onChange={(event) => setKind(event.target.value)}
        >
          <option value="">{en ? 'All types' : '전체 종류'}</option>
          <option value="page">{t('files.subpage')}</option>
          <option value="database">{t('files.database')}</option>
          <option value="row">{t('files.row')}</option>
        </select>
      </div>
      {active ? (
        <>
          <div className="page-match-summary">
            <span role="status">
              {checking
                ? t('loading')
                : !matches.length
                  ? en
                    ? 'No matches'
                    : '검색 결과 없음'
                  : en
                    ? matches.length + (matches.length === 1 ? ' match' : ' matches')
                    : matches.length + '건'}
            </span>
            <button type="button" onClick={reset}>
              {en ? 'Reset' : '초기화'}
            </button>
          </div>
          <ul ref={results} className="page-matches">
            {matches.map(({ page, title, path, kind }) => {
              const Icon = icons[kind];
              return (
                <li key={page.id}>
                  <a
                    data-page-link=""
                    href={href(page)}
                    aria-current={current === page ? 'page' : undefined}
                  >
                    <small>
                      <Icon aria-hidden size={14} />
                      {t(kind === 'page' ? 'files.subpage' : 'files.' + kind)}
                    </small>
                    <span>{title}</span>
                    <small>{path}</small>
                  </a>
                </li>
              );
            })}
          </ul>
        </>
      ) : (
        children
      )}
    </>
  );
}
