import { useState } from 'react';
import { ArrowUpRight, ListFilter, PencilLine } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import type { Page, PageControls, Property } from './editor';
import { sourceActive } from './SourceLinks';

function useLabel() {
  const { i18n } = useTranslation();
  return (ko: string, en: string) => i18n.language === 'en' ? en : ko;
}

export function relationTargets(view: PageControls, sourceId?: string) {
  return view.pages.filter(p => p.titlePropertyId && p.sourceId !== sourceId && !p.structureLocked &&
    sourceActive(p, view.pages) &&
    (view.isOwner || (p.sharedStructureEditable !== false && !p.rowsLimited && !p.columnsLimited)));
}

export function RelationCell({ view, property, row, documentId, ready, open }: {
  view: PageControls; property: Property; row: Page; documentId: string; ready: boolean; open: () => void;
}) {
  const label = useLabel();
  const values = row.values?.[property.id];
  const ids = new Set(Array.isArray(values) ? values : []);
  const target = view.pages.find(p => p.titlePropertyId && p.sourceId === property.targetId);
  const editable = view.canEdit && !property.readOnly && !row.rowReadOnly && row.state === 'active'
    && target && sourceActive(target, view.pages);
  const related = view.pages.filter(p => p.sourceId === property.targetId && p.rowId && ids.has(p.rowId));
  return (
    <div className="db-related">
      {related.map(p => (
        <a data-page-link="" key={p.id} href={'/docs/' + documentId + '/pages/' + p.id}>
          {p.title} <ArrowUpRight size={14} aria-hidden />
        </a>
      ))}
      {editable ? (
        <button disabled={!ready} aria-label={row.title + ' · ' + property.name + label(' · 관계 편집', ' · Edit relation')} onClick={open}>
          <PencilLine size={14} aria-hidden />
          {related.length ? label('편집', 'Edit') : label('행 연결', 'Link rows')}
        </button>
      ) : !related.length && <span className="db-empty">{label('비어 있음', 'Empty')}</span>}
    </div>
  );
}

export function RelationPicker({ property, pages, selected, update, disabled }: {
  property: Property; pages: Page[]; selected: string[]; update: (ids: string[]) => void; disabled: boolean;
}) {
  const label = useLabel();
  const [query, search] = useState('');
  const target = pages.find(p => p.titlePropertyId && p.sourceId === property.targetId);
  const rows = pages.filter(p => p.sourceId === property.targetId && p.rowId);
  const matches = rows.map((row, i) => ({ row, number: i + 1 }))
    .filter(({ row }) => row.title.toLowerCase().includes(query.trim().toLowerCase()));
  return (
    <>
      <label>
        <span><ListFilter size={16} aria-hidden />{target?.title} · {label('행 검색', 'Find rows')}</span>
        <input type="search" autoFocus autoComplete="off" value={query}
          disabled={disabled} onChange={e => search(e.target.value)} />
      </label>
      <fieldset className="db-access-options db-relation-options" disabled={disabled}>
        <legend>{property.name} · {label('선택', 'Selected')} {selected.length}</legend>
        {matches.map(({ row, number }) => {
          const id = row.rowId!;
          const checked = selected.includes(id);
          const locked = row.state !== 'active' || row.rowReadOnly;
          return (
            <label key={id}>
              <input type="checkbox" checked={checked} disabled={locked}
                onChange={() => update(checked ? selected.filter(value => value !== id) : [...selected, id])} />
              <span>{number} · {row.title}{locked && label(' (읽기 전용)', ' (read only)')}</span>
            </label>
          );
        })}
        {!matches.length && <small>{label('일치하는 행이 없습니다.', 'No matching rows.')}</small>}
      </fieldset>
      <small>{label('선택을 해제하면 양쪽 표에서 연결이 사라집니다.', 'Unchecking a row removes the link in both tables.')}</small>
    </>
  );
}
