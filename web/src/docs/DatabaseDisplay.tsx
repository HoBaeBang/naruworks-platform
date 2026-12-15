import { useState } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from 'react-i18next';
import { Plus } from 'lucide-react';
import { Modal } from '../Common';
import type { Page, PageControls } from './editor';

type Props = { view: PageControls; ready: boolean };

export function DatabaseDisplay({ source, view, ready }: Props & { source: Page }) {
  const { i18n } = useTranslation();
  const label = (ko: string, en: string) => (i18n.language === 'en' ? en : ko);
  return (
    <button
      className="drive-btn"
      disabled={!ready}
      onClick={() => source.sourceId && view.run({
        action: 'database',
        sourceId: source.sourceId,
        change: { action: 'setInline', inline: !source.inline },
      })}
    >
      {source.inline
        ? label('전체 페이지로 전환', 'Turn into full page')
        : label('인라인으로 전환', 'Turn into inline database')}
    </button>
  );
}

export function InlineRow({ sourceId, view, ready }: Props & { sourceId: string }) {
  const { i18n, t } = useTranslation();
  const label = (ko: string, en: string) => (i18n.language === 'en' ? en : ko);
  const [seq, open] = useState<number>();
  const [name, edit] = useState('');
  const [saving, pending] = useState(false);
  const [failed, fail] = useState(false);
  const action = label('행 추가', 'Add row');
  const stale = failed || seq !== view.headSeq;
  const close = () => { if (!saving) open(undefined); };
  const disabled = saving || !ready || stale || !name.trim();
  return (
    <>
      <button
        className="drive-btn"
        disabled={!ready}
        onClick={() => {
          edit('');
          fail(false);
          open(view.headSeq);
        }}
      >
        <Plus aria-hidden size={16} />
        {action}
      </button>
      {seq !== undefined && createPortal(
        <Modal title={action} close={close}>
          <form
            className="page-form"
            onSubmit={(event) => {
              event.preventDefault();
              if (disabled) return;
              const accepted = view.run(
                { action: 'createRow', sourceId, title: name.trim(), id: crypto.randomUUID() },
                (code) => {
                  pending(false);
                  if (code) fail(true);
                  else open(undefined);
                },
              );
              if (accepted) pending(true);
              else fail(true);
            }}
          >
            <label>
              {label('행 제목', 'Row title')}
              <input
                autoFocus
                required
                disabled={saving}
                maxLength={200}
                value={name}
                onChange={(event) => edit(event.target.value)}
              />
            </label>
            {stale && !saving && (
              <>
                <p role="alert">
                  {label('문서가 변경되었습니다. 입력을 확인해 주세요.', 'The document changed. Review your draft.')}
                </p>
                <button
                  className="drive-btn"
                  type="button"
                  disabled={!ready}
                  onClick={() => {
                    fail(false);
                    open(view.headSeq);
                  }}
                >
                  {label('최신 내용 확인 후 입력 유지', 'Keep draft after review')}
                </button>
              </>
            )}
            <div className="drive-controls">
              <button type="button" className="drive-btn" disabled={saving} onClick={close}>
                {t('files.cancel')}
              </button>
              <button className="drive-btn primary" disabled={disabled}>{action}</button>
            </div>
          </form>
        </Modal>,
        document.body,
      )}
    </>
  );
}
