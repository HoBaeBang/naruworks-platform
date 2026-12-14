import { useState } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from 'react-i18next';
import { ListOrdered } from 'lucide-react';
import { Modal } from '../Common';
import type { PageControls, Property } from './editor';

type Props = {
  sourceId: string;
  properties: Property[];
  view: PageControls;
  ready: boolean;
};

export function PropertyOrder({ sourceId, properties, view, ready }: Props) {
  const { i18n } = useTranslation();
  const label = (ko: string, en: string) => (i18n.language === 'en' ? en : ko);
  const title = label('속성 순서', 'Property order');
  const [draft, setDraft] = useState<{ seq: number; id: string; position: number }>();
  const [saving, pending] = useState(false);
  const [failed, fail] = useState(false);
  const index = properties.findIndex((p) => p.id === draft?.id);
  const stale = failed || draft?.seq !== view.headSeq || index < 0;
  const disabled = !ready || saving || stale || index === draft?.position;
  const preview = [...properties];
  if (draft && !stale) {
    const [selected] = preview.splice(index, 1);
    preview.splice(draft.position, 0, selected);
  }

  function start() {
    fail(false);
    setDraft({ seq: view.headSeq, id: properties[0].id, position: 0 });
  }
  function close() {
    if (!saving) setDraft(undefined);
  }
  function save() {
    if (disabled || !draft) return;
    const accepted = view.run(
      { action: 'database', sourceId, change: { action: 'moveProperty', propertyId: draft.id, position: draft.position } },
      (code) => {
        pending(false);
        if (code) fail(true);
        else setDraft(undefined);
      },
    );
    if (accepted) pending(true);
    else fail(true);
  }

  return (
    <>
      <button className="drive-btn" type="button" disabled={!ready} onClick={start}>
        <ListOrdered size={16} aria-hidden />
        {title}
      </button>
      {draft && !view.checkingColumns && createPortal(
        <Modal title={title} close={close}>
          <form className="page-form db-form" onSubmit={(event) => { event.preventDefault(); save(); }}>
            <p>{label('제목은 첫 칸에 고정됩니다. 표와 모든 행에 같은 순서를 적용합니다.',
              'The title stays first. This order applies to the table and every row.')}</p>
            {stale ? (
              <>
                <p role="alert">{label('최신 순서를 확인하고 다시 선택해 주세요.', 'Review the latest order and select again.')}</p>
                <button type="button" className="drive-btn" onClick={start} disabled={!ready || saving}>
                  {label('최신 순서 확인', 'Review latest order')}
                </button>
              </>
            ) : (
              <>
                <label>
                  {label('이동할 속성', 'Property to move')}
                  <select autoFocus disabled={saving} value={draft.id} onChange={(e) => {
                    setDraft({ ...draft, id: e.target.value, position: e.target.selectedIndex });
                  }}>
                    {properties.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
                  </select>
                </label>
                <label>
                  {label('제목 다음 순서', 'Position after title')}
                  <select disabled={saving} value={draft.position}
                    onChange={(e) => setDraft({ ...draft, position: Number(e.target.value) })}>
                    {properties.map((p, i) => <option key={p.id} value={i}>
                      {i + 1}{label('번째', '')}{index === i && label(' (현재)', ' (current)')}
                    </option>)}
                  </select>
                </label>
                <ol className="db-order" aria-live="polite" aria-label={label('순서 미리 보기', 'Order preview')}>
                  {preview.map((p) => <li key={p.id}>{draft.id === p.id ? <strong>{p.name}</strong> : p.name}</li>)}
                </ol>
              </>
            )}
            <div className="drive-controls">
              <button className="drive-btn" type="button" onClick={close} disabled={saving}>{label('취소', 'Cancel')}</button>
              <button className="drive-btn primary" type="submit" disabled={disabled}>{label('순서 저장', 'Save order')}</button>
            </div>
          </form>
        </Modal>,
        document.body,
      )}
    </>
  );
}
