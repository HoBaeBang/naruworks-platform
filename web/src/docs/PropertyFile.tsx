import { useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { Download, Paperclip, RefreshCw } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { Modal } from '../Common';
import { fetchAttachment, type Attachment } from './attachments';
import type { Page, PageControls, Property } from './editor';

function size(bytes: number) {
  if (bytes < 1024) return bytes + ' B';
  if (bytes < 1048576) return (bytes / 1024).toFixed(1) + ' KiB';
  return (bytes / 1048576).toFixed(1) + ' MiB';
}

function DownloadFile({ file, documentId, rowId, propertyId }: {
  file: Attachment; documentId: string; rowId: string; propertyId: string;
}) {
  const { i18n } = useTranslation();
  const en = i18n.language === 'en';
  const [busy, loading] = useState(false);
  const [failed, fail] = useState(false);
  const request = useRef<AbortController | undefined>(undefined);
  useEffect(() => () => request.current?.abort(), []);
  async function download() {
    const controller = new AbortController();
    request.current = controller;
    loading(true);
    fail(false);
    try {
      const blob = await fetchAttachment(
        file, '/docs/documents/' + documentId, controller.signal, { rowId, propertyId },
      );
      if (controller.signal.aborted) return;
      const link = document.createElement('a');
      link.download = file.name;
      link.href = URL.createObjectURL(blob);
      link.click();
      window.setTimeout(() => URL.revokeObjectURL(link.href), 30000);
    } catch {
      if (!controller.signal.aborted) fail(true);
    } finally {
      loading(false);
    }
  }
  return (
    <>
      <button
        className="db-file-download"
        aria-label={file.name + (en ? ' Download' : ' 다운로드')}
        disabled={busy}
        onClick={download}
      >
        <Download size={15} aria-hidden />
        <span><bdi>{file.name}</bdi><small>{size(file.size)}</small></span>
      </button>
      {failed && <small role="alert">{en ? 'Check file or access.' : '파일과 접근 권한을 확인해 주세요.'}</small>}
    </>
  );
}

export function FileCell({ documentId, row, property, editable, ready, open }: {
  documentId: string; row: Page; property: Property; editable: boolean; ready: boolean; open: () => void;
}) {
  const en = useTranslation().i18n.language === 'en';
  const file = row.files?.[property.id];
  const label = file ? (en ? 'Edit file' : '첨부 편집') : (en ? 'Attach file' : '파일 첨부');
  return (
    <div className="db-file">
      {file && row.rowId && (
        <DownloadFile key={file.id} documentId={documentId} file={file} rowId={row.rowId} propertyId={property.id} />
      )}
      {editable ? (
        <button
          className="db-file-edit"
          aria-label={[row.title, property.name, label].join(' · ')}
          disabled={!ready}
          onClick={open}
        >
          {file ? <RefreshCw size={14} aria-hidden /> : <Paperclip size={15} aria-hidden />}
          {label}
        </button>
      ) : !file && <span className="db-empty">{en ? 'Empty' : '비어 있음'}</span>}
    </div>
  );
}

export function FileDialog({ sourceId, row, property, view, ready, close }: {
  sourceId?: string; row?: Page; property?: Property; view: PageControls; ready: boolean; close: () => void;
}) {
  const { t, i18n } = useTranslation();
  const label = (ko: string, en: string) => (i18n.language === 'en' ? en : ko);
  const [base, review] = useState(view.headSeq);
  const [file, choose] = useState<File>();
  const [saving, pending] = useState(false);
  const [error, fail] = useState(false);
  const stale = base !== view.headSeq;
  const current = property && row?.files?.[property.id];
  const invalid = file && (file.size === 0 || file.size > 10 * 1024 * 1024);
  useEffect(() => {
    if (!file) return;
    const guard = (event: BeforeUnloadEvent) => event.preventDefault();
    window.addEventListener('beforeunload', guard);
    return () => window.removeEventListener('beforeunload', guard);
  }, [file]);
  if (view.checkingColumns) return null;
  const writable = view.canEdit && row?.state === 'active' && !row.rowReadOnly && property && !property.readOnly;
  const blocked = !ready || !writable || stale || saving;
  function save(remove: boolean) {
    if (blocked || !sourceId || !row?.rowId || !property) return;
    const address = { rowId: row.rowId, propertyId: property.id };
    const operation = remove
      ? { action: 'database' as const, sourceId, change: { action: 'clearValue' as const, ...address } }
      : file && !invalid && { action: 'uploadCell' as const, file, sourceId, ...address };
    if (!operation) return;
    fail(false);
    const started = view.run(operation, (code) => {
      pending(false);
      if (code) fail(true);
      else close();
    });
    if (started) pending(true);
    else fail(true);
  }
  return createPortal(
    <Modal title={label('첨부 편집', 'Edit file')} close={() => !saving && close()}>
      <form className="page-form db-form doc-property-detail" onSubmit={(e) => { e.preventDefault(); save(false); }}>
        {writable ? (
          <>
            <strong>{row.title} · {property.name}</strong>
            {current && (
              <p>{label('현재 파일', 'Current file')} · <bdi>{current.name}</bdi> ({size(current.size)})</p>
            )}
            <label className="db-choose-file">
              <span className="drive-btn">{label('파일 선택', 'Choose file')}</span>
              <bdi>{file?.name || label('선택한 파일 없음', 'No file selected')}</bdi>
              <input
                aria-label={label('파일 선택', 'Choose file')}
                type="file"
                disabled={saving}
                onChange={(e) => { choose(e.target.files?.[0]); fail(false); }}
              />
            </label>
            <p>{label('셀당 파일 한 개 · 파일당 10 MiB · 문서당 32 MiB',
              'One file per cell · 10 MiB per file · 32 MiB per document')}</p>
            {invalid && <p role="alert">{label('1바이트부터 10 MiB까지 선택할 수 있습니다.', 'Choose a file from 1 byte to 10 MiB.')}</p>}
            {stale && !saving ? (
              <>
                <p role="alert">{label('문서가 변경되었습니다. 현재 파일을 확인해 주세요.', 'The document changed. Review the current file.')}</p>
                <button
                  type="button"
                  className="drive-btn"
                  disabled={!ready}
                  onClick={() => { review(view.headSeq); fail(false); }}
                >
                  {label('최신 파일 확인 후 계속', 'Continue after review')}
                </button>
              </>
            ) : error && (
              <p role="alert">{label('저장하지 못했습니다. 파일 이름, 용량과 권한을 확인해 주세요.', 'Check the file name, storage limit and access.')}</p>
            )}
            {saving && <p role="status">{label('저장 중', 'Saving')}</p>}
          </>
        ) : <p role="alert">{label('현재 첨부를 변경할 수 없습니다.', 'File editing is unavailable.')}</p>}
        <div className="drive-controls">
          <button type="button" disabled={saving} className="drive-btn" onClick={close}>{t('files.cancel')}</button>
          {current && writable && (
            <button type="button" className="drive-btn" disabled={blocked} onClick={() => save(true)}>
              {label('첨부 제거', 'Remove file')}
            </button>
          )}
          <button className="drive-btn primary" disabled={blocked || !file || invalid}>
            {current ? label('파일 교체', 'Replace file') : label('파일 첨부', 'Attach file')}
          </button>
        </div>
      </form>
    </Modal>,
    document.body,
  );
}
