import { useState } from 'react';
import { createPortal } from 'react-dom';
import { ArrowRightLeft, Link2, Unlink } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { Modal } from '../Common';
import type { DatabaseChange } from './commands';
import type { Page, PageControls } from './editor';

type Props = {
  host: Page;
  linked?: Page;
  view: PageControls;
  ready: boolean;
  select: (id?: string) => void;
};
type Action = 'linkSource' | 'moveSource' | 'unlinkSource';
type Task = { action: Action; seq: number; source?: string };

export function sourceActive(source: Page, pages: Page[]) {
  let page: Page | undefined = source;
  while (page) {
    if (page.state !== 'active' || page.rowReadOnly) return false;
    const parent: string | null = page.parentId;
    if (!parent) return true;
    page = pages.find((p) => p.id === parent);
  }
  return false;
}

export function SourceLinks({ host, linked, view, ready, select }: Props) {
  const { i18n, t } = useTranslation();
  const label = (ko: string, en: string) => (i18n.language === 'en' ? en : ko);
  const [task, open] = useState<Task>();
  const [choice, choose] = useState('');
  const [saving, pending] = useState(false);
  const [error, fail] = useState(false);
  const sourceId = host.sourceId;
  const sources = view.pages.filter((p) => p.titlePropertyId && p.sourceId);
  const links = host.linkedSourceIds ?? [];
  const byId = new Map(sources.map((p) => [p.sourceId, p]));
  function editable(page: Page) {
    return view.canEdit && !page.structureLocked && sourceActive(page, view.pages) &&
      (view.isOwner || (page.sharedStructureEditable !== false && !page.rowsLimited && !page.columnsLimited));
  }
  const canManage = editable(host);
  const move = task?.action === 'moveSource';
  const unlink = task?.action === 'unlinkSource';
  const actions = {
    linkSource: label('원본 연결', 'Link source'),
    moveSource: label('연결 이동', 'Move link'),
    unlinkSource: label('연결 해제', 'Unlink source'),
  };
  const mayChange = linked && editable(linked);
  const stale = task?.seq !== view.headSeq;
  const candidates = task ? sources.filter((p) =>
    p.sourceId && p.id !== host.id && editable(p) &&
    (move ? p.id !== linked?.id : !links.includes(p.sourceId)),
  ) : [];
  const target = candidates.find((p) => p.sourceId === choice);
  const blocked = !ready || saving || stale || error || (!unlink && !target);
  function begin(action: Action) {
    open({ action, seq: view.headSeq, source: linked?.sourceId });
    choose('');
    fail(false);
  }
  function close() {
    if (!saving) open(undefined);
  }
  function submit() {
    if (!sourceId || !task || blocked) return;
    let change: DatabaseChange;
    if (task.action === 'linkSource') change = { action: task.action, targetId: choice };
    else {
      if (!linked?.sourceId || linked.sourceId !== task.source || !mayChange) return;
      change = task.action === 'moveSource'
        ? { action: task.action, targetId: linked.sourceId, destinationId: choice }
        : { action: task.action, targetId: linked.sourceId };
    }
    const accepted = view.run({ action: 'database', sourceId, change }, (code) => {
      pending(false);
      if (code) fail(true);
      else {
        open(undefined);
        select(change.action === 'linkSource' ? choice : undefined);
      }
    });
    if (accepted) pending(true);
    else fail(true);
  }
  // 권한을 다시 확인하는 동안에는 후보와 이전 선택 모두 표시하지 않는다.
  if (!sourceId || view.checkingColumns || (!links.length && !canManage)) return null;
  return (
    <div className="db-sources">
      {links.length > 0 && (
        <label>
          {label('표시할 원본', 'Displayed source')}
          <select
            value={linked?.sourceId ?? sourceId}
            disabled={!ready || saving}
            onChange={(e) => select(e.target.value === sourceId ? undefined : e.target.value)}
          >
            <option value={sourceId}>{host.title} · {label('이 페이지', 'This page')}</option>
            {links.map((id, i) => (
              <option key={id} value={id}>{i + 1} · {byId.get(id)?.title}</option>
            ))}
          </select>
        </label>
      )}
      {canManage && (
        <div className="db-link-actions">
          <button className="drive-btn" disabled={!ready} onClick={() => begin('linkSource')}>
            <Link2 aria-hidden size={15} />{actions.linkSource}
          </button>
          {mayChange && (
            <>
              <button className="drive-btn" disabled={!ready} onClick={() => begin('moveSource')}>
                <ArrowRightLeft aria-hidden size={15} />{actions.moveSource}
              </button>
              <button className="drive-btn" disabled={!ready} onClick={() => begin('unlinkSource')}>
                <Unlink aria-hidden size={15} />{actions.unlinkSource}
              </button>
            </>
          )}
        </div>
      )}
      {task && canManage && (task.action === 'linkSource' || (mayChange && task.source === linked?.sourceId)) && createPortal(
        <Modal title={actions[task.action]} close={close}>
          <form className="page-form" onSubmit={(e) => { e.preventDefault(); submit(); }}>
            {stale || error ? (
              <p role="alert">
                {error
                  ? label('연결을 변경할 수 없습니다. 중복 또는 순환 연결과 편집 권한을 확인해 주세요.',
                    'Cannot update links. Check for duplicate or circular links and review permissions.')
                  : label('문서가 변경되었습니다. 창을 닫고 원본을 다시 확인해 주세요.',
                    'The document changed. Close this dialog and review the sources.')}
              </p>
            ) : (
              <>
                <p>
                  {unlink
                    ? label('이 페이지에서 연결만 해제합니다. 원본과 행은 그대로 남습니다.',
                      'Only the link on this page will be removed. The source and rows will remain.')
                    : move
                      ? label('선택한 원본과의 연결을 다른 데이터베이스로 옮깁니다. 원본 페이지는 이동하지 않습니다.',
                        'Move this link to another database. The source page will stay where it is.')
                      : label('같은 문서의 원본을 연결합니다. 행과 셀을 편집하면 원본에도 반영됩니다.',
                        'Link a source from this document. Changes to rows and cells will update the source.')}
                </p>
                {(move || unlink) && <strong>{linked?.title}</strong>}
                {!unlink && (candidates.length ? (
                  <label>
                    {move ? label('이동할 데이터베이스', 'Destination database') : label('연결할 원본', 'Source to link')}
                    <select required value={choice} disabled={saving} onChange={(e) => choose(e.target.value)}>
                      <option value="">{label('선택해 주세요', 'Choose a database')}</option>
                      {candidates.map((p, i) => (
                        <option key={p.id} value={p.sourceId}>{i + 1} · {p.title}</option>
                      ))}
                    </select>
                  </label>
                ) : <p role="status">{label('선택할 수 있는 데이터베이스가 없습니다.', 'No databases available.')}</p>)}
              </>
            )}
            <div className="drive-controls">
              <button type="button" className="drive-btn" disabled={saving} onClick={close}>{t('files.cancel')}</button>
              <button className="drive-btn primary" disabled={blocked}>{actions[task.action]}</button>
            </div>
          </form>
        </Modal>,
        document.body,
      )}
    </div>
  );
}
