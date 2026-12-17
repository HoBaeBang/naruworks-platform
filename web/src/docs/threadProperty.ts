import type { Page, PageControls } from './editor';

export function threadRow(view: PageControls, row?: Page, source?: Page) {
  if (!row?.rowId || view.checkingColumns) return;
  const table = source ?? view.pages.find((p) => p.id === row.parentId);
  return {
    fields: table?.properties ?? [],
    seq: view.headSeq,
    access: Math.max(view.columnSeq, view.rowSeq),
    enabled: (view.canEdit || !!view.canComment) && !row.rowReadOnly && row.state === 'active',
  };
}

export function focusProperty(id: string) {
  const element = document.getElementById('doc-property-' + id);
  if (!element) return;
  element.focus({ preventScroll: true });
  element.scrollIntoView({ block: 'center' });
}
