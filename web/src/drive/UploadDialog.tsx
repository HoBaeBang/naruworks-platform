import { useEffect, useRef, useState } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { FileUp, FolderUp, LoaderCircle, CheckCircle2, AlertCircle } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { Modal } from '../Common';
import { ApiError } from '../api';
import { useDriveError, type Scope } from './model';
import { upload } from './transfer';

export function UploadDialog({
  scope,
  parent,
  close,
}: {
  scope: Scope;
  parent: string | null;
  close: () => void;
}) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const controller = useRef<AbortController | null>(null);
  const [cancelled, setCancelled] = useState(false);
  useEffect(() => () => controller.current?.abort(), []);
  const send = useMutation({
    mutationFn: ({
      files,
      folder,
      signal,
    }: {
      files: File[];
      folder: boolean;
      signal: AbortSignal;
    }) => upload(scope.sessionId, parent, files, folder, signal),
    onSettled: () => {
      controller.current = null;
      void client.invalidateQueries({ queryKey: ['drive', scope.sessionId, 'items'] });
    },
  });
  useDriveError(send.error, scope.expire);
  function cancel() {
    if (controller.current) {
      setCancelled(true);
      controller.current.abort();
    } else close();
  }
  const result = send.data;
  const failure = send.error instanceof ApiError ? send.error : null;
  let error = 'uploadFailed';
  if (
    failure &&
    ['MISSING_UPLOAD_PART', 'UPLOAD_SIZE_MISMATCH', 'UPLOAD_PART_MISMATCH'].includes(failure.code)
  )
    error = 'incomplete';
  else if (failure?.code === 'FILE_TOO_LARGE') error = 'tooBig';
  else if (failure?.status === 413) error = 'folderLimit';
  else if (failure?.status === 422) error = 'badUpload';
  else if (failure?.status === 403) error = 'forbidden';
  return (
    <Modal title={t('files.upload')} close={cancel}>
      {send.isPending ? (
        <div className="transfer-progress">
          <LoaderCircle size={24} />
          <span role="status">{t('transfer.uploading')}</span>
          <button className="drive-btn" onClick={cancel} disabled={cancelled}>
            {t('files.cancel')}
          </button>
        </div>
      ) : (
        <>
          {result && (
            <div role="status" className="transfer-result">
              {result.uploadedCount > 0 ? <CheckCircle2 size={21} /> : <AlertCircle size={21} />}
              {result.uploadedCount > 0
                ? t('transfer.complete', { count: result.uploadedCount })
                : t('transfer.none')}
            </div>
          )}
          {result && result.skipped.length > 0 && (
            <div className="transfer-skipped">
              <h3>{t('transfer.skipped')}</h3>
              <ul>
                {result.skipped.map((file, index) => (
                  <li key={index}>
                    <bdi>{file.relativePath}</bdi>
                    <small>
                      {t(
                        file.reason === 'EMPTY_FILE'
                          ? 'transfer.zero'
                          : file.reason === 'FILE_TOO_LARGE'
                            ? 'transfer.tooBig'
                            : 'transfer.badUpload',
                      )}
                    </small>
                  </li>
                ))}
              </ul>
            </div>
          )}
          {send.isError && (
            <p role="alert" className="transfer-message">
              {t(cancelled ? 'transfer.cancelled' : 'transfer.' + error)}
            </p>
          )}
          {!result?.uploadedCount ? (
            <>
              <div className="upload-choices">
                {[false, true].map((folder) => {
                  const label = t(folder ? 'transfer.folder' : 'transfer.file');
                  const Icon = folder ? FolderUp : FileUp;
                  return (
                    <label key={label}>
                      <Icon size={28} strokeWidth={1.6} />
                      {label}
                      <input
                        type="file"
                        aria-label={label}
                        {...(folder ? { webkitdirectory: '' } : {})}
                        onChange={(e) => {
                          const files = Array.from(e.target.files ?? []);
                          e.target.value = '';
                          if (!files.length || controller.current) return;
                          const job = new AbortController();
                          controller.current = job;
                          setCancelled(false);
                          send.mutate({ files, folder, signal: job.signal });
                        }}
                      />
                    </label>
                  );
                })}
              </div>
              <p className="transfer-hint">{t('transfer.limit')}</p>
            </>
          ) : (
            <button className="drive-btn primary transfer-done" onClick={close}>
              {t('transfer.done')}
            </button>
          )}
        </>
      )}
    </Modal>
  );
}
