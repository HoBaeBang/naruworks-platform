import { useState } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from 'react-i18next';
import { LockKeyhole, UnlockKeyhole } from 'lucide-react';
import { Modal } from '../Common';
import type { PageControls } from './editor';

type Props = {
  sourceId: string;
  locked: boolean;
  view: PageControls;
  ready: boolean;
};

export function StructureLock({ sourceId, locked, view, ready }: Props) {
  const { i18n, t } = useTranslation();
  const label = (ko: string, en: string) => (i18n.language === 'en' ? en : ko);
  const [seq, open] = useState<number>();
  const [saving, pending] = useState(false);
  const [failed, fail] = useState(false);
  const action = locked
    ? label('구조 잠금 해제', 'Unlock structure')
    : label('구조 잠금', 'Lock structure');
  const Icon = locked ? UnlockKeyhole : LockKeyhole;
  const stale = seq !== view.headSeq || failed;
  const close = () => {
    if (!saving) open(undefined);
  };
  function confirm() {
    if (stale || !ready || saving) return;
    const accepted = view.run(
      { action: 'database', sourceId, change: { action: 'setStructureLock', locked: !locked } },
      (code) => {
        pending(false);
        if (code) fail(true);
        else open(undefined);
      },
    );
    if (accepted) pending(true);
    else fail(true);
  }
  return (
    <>
      <button
        type="button"
        className="drive-btn"
        disabled={!ready}
        onClick={() => {
          fail(false);
          open(view.headSeq);
        }}
      >
        <Icon size={15} aria-hidden />
        {action}
      </button>
      {seq !== undefined &&
        createPortal(
          <Modal title={label('데이터베이스 구조', 'Database structure')} close={close}>
            <div className="page-actions">
              {stale ? (
                <p role="alert">
                  {label(
                    '문서가 변경되었습니다. 닫고 현재 잠금 상태를 확인해 주세요.',
                    'The document changed. Close and check the current lock status.',
                  )}
                </p>
              ) : (
                <>
                  <p>
                    {locked
                      ? label(
                          '구조 편집 권한이 있는 사용자가 속성을 다시 추가하거나 이름을 바꾸고 삭제할 수 있습니다.',
                          'Editors with structure access will be able to add, rename and delete properties again.',
                        )
                      : label(
                          '속성 추가·이름 변경·삭제를 막습니다. 편집자는 행을 추가하고 제목·본문·값을 수정할 수 있습니다.',
                          'Prevent adding, renaming and deleting properties. Editors can still add rows and edit their titles, content and values.',
                        )}
                  </p>
                  <p>
                    {label(
                      '페이지 잠금은 그대로 유지됩니다.',
                      'Existing page locks stay in effect.',
                    )}
                  </p>
                  <div className="drive-controls">
                    <button className="drive-btn" disabled={saving} onClick={close}>
                      {t('files.cancel')}
                    </button>
                    <button className="drive-btn primary" disabled={!ready || saving} onClick={confirm}>
                      {action}
                    </button>
                  </div>
                </>
              )}
            </div>
          </Modal>,
          document.body,
        )}
    </>
  );
}
