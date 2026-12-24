import { lazy, Suspense, useLayoutEffect, useState } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from 'react-i18next';
import { ArrowUpRight, CalendarRange, ChevronDown, ListChecks } from 'lucide-react';
import { Modal } from '../Common';
import type { Page, PageControls } from './editor';
import './sprints.css';

function useLabel() {
  const en = useTranslation().i18n.language === 'en';
  return (ko: string, english: string) => en ? english : ko;
}

export function MyTasks({ documentId, pageId, pages }: { documentId: string; pageId?: string; pages: Page[] }) {
  const label = useLabel();
  const [open, show] = useState(false);
  const [query, search] = useState('');
  useLayoutEffect(() => show(false), [pageId]);
  const mine = pages.filter(p => p.rowId && p.myTask);
  const title = label('내 작업', 'My tasks');
  const sources = new Map(pages.filter(p => p.titlePropertyId).map(p => [p.id, p.title]));
  const source = (p: Page) => sources.get(p.parentId ?? '') ?? '';
  const visible = mine.filter(p => [source(p), p.title].some(s => s.toLowerCase().includes(query.trim().toLowerCase())));
  return <>
    <button className="doc-my-tasks" aria-label={title} onClick={() => { search(''); show(true); }}>
      <ListChecks size={17} aria-hidden />{title}<b>{mine.length}</b>
    </button>
    {open && createPortal(<Modal title={title} close={() => show(false)}>
      <div className="page-form my-tasks">
        <p>{label('현재 문서에서 내가 담당하는 작업', 'Assigned to me in this document')} · {visible.length}</p>
        <label>{label('표 또는 작업 검색', 'Search tables or tasks')}
          <input type="search" value={query} onChange={e => search(e.target.value)} />
        </label>
        {!visible.length && <p role="status">{label('표시할 작업이 없습니다.', 'No tasks to show.')}</p>}
        <ul>{visible.map(p => <li key={p.id}>
          <a data-page-link="" href={'/docs/' + documentId + '/pages/' + p.id}>
            <small>{source(p)}</small><strong>{p.title}</strong><ArrowUpRight size={16} aria-hidden />
          </a>
        </li>)}</ul>
      </div>
    </Modal>, document.body)}
  </>;
}

export type SprintProps = { documentId: string; source: Page; rows: Page[]; view: PageControls; ready: boolean };

const SprintPanel = lazy(() => import('./SprintPanel'));

export function Sprints(props: SprintProps) {
  const label = useLabel();
  const [open, expand] = useState(false);
  const active = props.source.sprints?.find(s => s.state === 'active');
  const title = label('스프린트', 'Sprints');
  return <section className="db-sprints" aria-label={title}>
    <button className="sprint-toggle" aria-expanded={open} onClick={() => expand(!open)}>
      <CalendarRange size={16} aria-hidden />{title}
      {active && <span>{label('진행 중', 'Active')} · {active.name}</span>}
      <ChevronDown size={16} aria-hidden />
    </button>
    {open && <Suspense fallback={<p role="status">{label('스프린트를 여는 중…', 'Opening sprints…')}</p>}>
      <SprintPanel {...props} />
    </Suspense>}
  </section>;
}
