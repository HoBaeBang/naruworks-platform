import { useEffect, useState } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from 'react-i18next';
import { Columns3 } from 'lucide-react';
import { get } from '../api';
import { Modal } from '../Common';
import type { ColumnMode } from './commands';
import type { PageControls, Property } from './editor';

type Member = { id: string; name: string; role: string; limits: Record<string, ColumnMode> };
type Props = {
  documentId: string;
  pageId: string;
  sourceId: string;
  properties: Property[];
  view: PageControls;
  ready: boolean;
};

export function ColumnAccess(props: Props) {
  const { i18n } = useTranslation();
  const title = i18n.language === 'en' ? 'Column access' : '열 권한';
  const [open, show] = useState(false);
  return (
    <>
      <button className="drive-btn" disabled={!props.ready} onClick={() => show(true)}>
        <Columns3 size={15} aria-hidden />
        {title}
      </button>
      {open && createPortal(
        <Settings {...props} title={title} close={() => show(false)} />,
        document.body,
      )}
    </>
  );
}

function Settings({
  documentId, pageId, sourceId, properties, view, ready, title, close,
}: Props & { title: string; close: () => void }) {
  const { i18n, t } = useTranslation();
  const label = (ko: string, en: string) => (i18n.language === 'en' ? en : ko);
  const [base] = useState(view.headSeq);
  const [members, setMembers] = useState<Member[]>();
  const [memberId, pick] = useState('');
  const [propertyId, select] = useState(properties[0].id);
  const [mode, choose] = useState<ColumnMode>();
  const [failed, fail] = useState(false);
  const [saving, pending] = useState(false);
  const path = '/docs/documents/' + documentId + '/pages/' + pageId + '/column-access/' + sourceId;
  useEffect(() => {
    const controller = new AbortController();
    get<Member[]>(path, controller.signal)
      .then((list) => {
        if (controller.signal.aborted) return;
        setMembers(list);
        pick(list[0]?.id ?? '');
      })
      .catch(() => { if (!controller.signal.aborted) fail(true); });
    return () => controller.abort();
  }, [path]);
  const member = members?.find((item) => item.id === memberId);
  const current = member?.limits[propertyId] ?? 'inherit';
  const stale = failed || view.headSeq !== base;
  const disabled = saving || stale || !ready || !member || !mode || mode === current;
  function save() {
    if (disabled || !mode) return;
    const accepted = view.run(
      { action: 'database', sourceId, change: { action: 'setColumnAccess', propertyId, memberId, mode } },
      (code) => {
        pending(false);
        if (code) fail(true);
        else close();
      },
    );
    if (accepted) pending(true);
    else fail(true);
  }
  return (
    <Modal title={title} close={() => !saving && close()}>
      <div className="page-form db-columns">
        {stale ? (
          <p role="alert">{label(
            '설정을 다시 열어 현재 공유 회원과 열을 확인해 주세요.',
            'Reopen settings to review current members and columns.',
          )}</p>
        ) : !members ? (
          <p role="status">{label('공유 회원 확인 중', 'Loading shared members')}</p>
        ) : !members.length ? (
          <p>{label('이 문서를 공유한 회원이 없습니다.', 'This document has no shared members.')}</p>
        ) : (
          <>
            <label>
              {label('공유 회원', 'Shared member')}
              <select value={memberId} disabled={saving} onChange={(e) => {
                pick(e.target.value);
                choose(undefined);
              }}>
                {members.map((m) => (
                  <option key={m.id} value={m.id}>
                    {m.name} · {m.role === 'edit' ? label('편집자', 'Editor') : label('열람자', 'Viewer')} · {m.id.slice(0, 8)}
                  </option>
                ))}
              </select>
            </label>
            <label>
              {label('대상 열', 'Column')}
              <select value={propertyId} disabled={saving} onChange={(e) => {
                select(e.target.value);
                choose(undefined);
              }}>
                {properties.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
              </select>
            </label>
            <label>
              {label('열 접근 범위', 'Column permission')}
              <select value={mode ?? current} disabled={saving} onChange={(e) => choose(e.target.value as ColumnMode)}>
                <option value="inherit">{label('기본 권한 상속', 'Inherit access')}</option>
                <option value="readOnly">{label('읽기 전용', 'Read only')}</option>
                <option value="hidden">{label('숨김', 'Hidden')}</option>
              </select>
            </label>
            <p>{label(
              '기본 권한을 상속하면 이 열의 제한이 해제됩니다. 드라이브와 페이지의 기존 권한은 유지됩니다.',
              'Inherit access to remove this limit. Existing Drive and page permissions still apply.',
            )}</p>
            <p>{label(
              '한 열이라도 제한하면 이 회원은 DB 구조를 변경하거나 복제할 수 없습니다. 다시 공유해도 제한은 유지됩니다.',
              'Any column limit prevents structural changes and duplication for this member. Limits persist when sharing resumes.',
            )}</p>
          </>
        )}
        <div className="drive-controls">
          <button className="drive-btn" disabled={saving} onClick={close}>{t('files.cancel')}</button>
          <button className="drive-btn primary" disabled={disabled} onClick={save}>
            {label('열 권한 저장', 'Save column access')}
          </button>
        </div>
      </div>
    </Modal>
  );
}
