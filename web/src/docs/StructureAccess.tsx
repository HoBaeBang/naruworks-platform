import { useState } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from 'react-i18next';
import { Users } from 'lucide-react';
import { Modal } from '../Common';
import type { PageControls } from './editor';

type Props = {
  sourceId: string;
  editable: boolean;
  view: PageControls;
  ready: boolean;
};

export function StructureAccess({ sourceId, editable, view, ready }: Props) {
  const { i18n, t } = useTranslation();
  const label = (ko: string, en: string) => (i18n.language === 'en' ? en : ko);
  const [seq, open] = useState<number>();
  const [choice, choose] = useState(editable);
  const [saving, pending] = useState(false);
  const [failed, fail] = useState(false);
  const title = label('공유 편집 권한', 'Shared editor permissions');
  const stale = seq !== view.headSeq || failed;
  const disabled = saving || !ready || stale || choice === editable;
  const close = () => {
    if (!saving) open(undefined);
  };
  const save = () => {
    if (disabled) return;
    const accepted = view.run(
      { action: 'database', sourceId, change: { action: 'setSharedStructure', editable: choice } },
      (code) => {
        pending(false);
        if (code) fail(true);
        else open(undefined);
      },
    );
    if (accepted) pending(true);
    else fail(true);
  };
  return (
    <>
      <button
        type="button"
        className="drive-btn"
        disabled={!ready}
        onClick={() => {
          choose(editable);
          fail(false);
          open(view.headSeq);
        }}
      >
        <Users size={15} aria-hidden />
        {title}
      </button>
      {seq !== undefined &&
        createPortal(
          <Modal title={title} close={close}>
            <div className="page-form">
              <fieldset className="db-access-options" disabled={saving}>
                <legend>
                  {label('이 DB의 모든 공유 편집자에게 적용', 'All shared editors of this database')}
                </legend>
                <label>
                  <input
                    type="radio"
                    name="access"
                    checked={!choice}
                    onChange={() => choose(false)}
                  />
                  {label('내용만 편집', 'Edit content only')}
                </label>
                <p>
                  {label(
                    '행을 추가하고 행의 제목·본문·값을 수정할 수 있습니다.',
                    'Editors can add rows and edit row titles, content and values.',
                  )}
                </p>
                <label>
                  <input
                    type="radio"
                    name="access"
                    checked={choice}
                    onChange={() => choose(true)}
                  />
                  {label('내용과 구조 편집', 'Edit content and structure')}
                </label>
                <p>
                  {label(
                    '속성과 구조 잠금을 변경하고 DB의 이름·위치·상태를 바꾸거나 복제할 수 있습니다.',
                    'Editors can also change properties and structure locks, rename, move, manage or duplicate the database.',
                  )}
                </p>
              </fieldset>
              <p>
                {label(
                  '기존 구조 잠금과 드라이브 권한은 그대로 유지됩니다.',
                  'Existing structure locks and Drive permissions stay in effect.',
                )}
              </p>
              {stale && (
                <p role="alert">
                  {label(
                    '문서가 변경되었습니다. 닫고 현재 권한을 확인해 주세요.',
                    'The document changed. Close and review the current permissions.',
                  )}
                </p>
              )}
              <div className="drive-controls">
                <button className="drive-btn" disabled={saving} onClick={close}>
                  {t('files.cancel')}
                </button>
                <button className="drive-btn primary" disabled={disabled} onClick={save}>
                  {label('권한 저장', 'Save permissions')}
                </button>
              </div>
            </div>
          </Modal>,
          document.body,
        )}
    </>
  );
}
