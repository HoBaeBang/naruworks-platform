import { Link } from 'react-router-dom';
import { useState, useEffect } from 'react';
import { useQuery } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import {
  Download,
  Users,
  Link2,
  Trash2,
  ChevronLeft,
  ChevronRight,
  File,
  FileArchive,
  FileImage,
  FileSpreadsheet,
  FileText,
  FileVideo,
  Folder,
  MoveRight,
  Pencil,
  X,
} from 'lucide-react';
import { ApiError, get } from '../api';
import { Feedback, Modal } from '../Common';
import { type Item, type Scope, kind, size, useDriveError } from './model';
import type { Task } from './FolderDialog';

export type View = {
  renderMode: 'text_preview' | 'image_preview' | 'pdf_preview' | 'metadata_only';
  previewText: string | null;
  previewDataUrl: string | null;
  truncated: boolean;
  downloadAllowed: boolean;
};
export function Icon({
  item,
  width = 21,
}: {
  item: Pick<Item, 'kind' | 'mimeType'>;
  width?: number;
}) {
  const mime = item.mimeType ?? '';
  const props = { size: width, strokeWidth: 1.6, 'aria-hidden': true } as const;
  if (item.kind === 'folder')
    return <Folder {...props} fill="currentColor" className="folder-icon" />;
  if (mime.startsWith('video/')) return <FileVideo {...props} className="image-icon" />;
  if (mime.startsWith('image/')) return <FileImage {...props} className="image-icon" />;
  if (/csv|spreadsheet|excel/.test(mime))
    return <FileSpreadsheet {...props} className="sheet-icon" />;
  if (mime.includes('pdf')) return <FileText {...props} className="pdf-icon" />;
  if (mime.includes('zip')) return <FileArchive {...props} className="archive-icon" />;
  if (mime === 'application/vnd.naruworks.document' || mime.startsWith('text/'))
    return <FileText {...props} className="text-icon" />;
  return <File {...props} />;
}

export function Preview({
  scope,
  item,
  allowDownload = true,
}: {
  scope: Scope;
  item: Item;
  allowDownload?: boolean;
}) {
  const { t } = useTranslation();
  const [page, setPage] = useState(1);
  const query = useQuery({
    queryKey: ['drive', scope.sessionId, 'view', item.id, item.updatedAt, page],
    queryFn: ({ signal }) =>
      get<View>('/drive/files/' + encodeURIComponent(item.id) + '/view?page=' + page, signal),
    retry: false,
    gcTime: 0,
  });
  useDriveError(query.error, scope.expire);
  const view = query.isError ? undefined : query.data;
  const pdf = view?.renderMode === 'pdf_preview';
  const status = query.error instanceof ApiError ? query.error.status : 0;
  return (
    <>
      {query.isPending ? (
        <Feedback text={t('loading')} />
      ) : query.isError ? (
        <>
          <Icon item={item} width={46} />
          <Feedback
            text={t(
              status === 403
                ? 'denied'
                : status === 422 && page > 1
                  ? 'files.noPage'
                  : 'files.previewError',
            )}
            retry={() => void query.refetch()}
          />
        </>
      ) : view ? (
        <PreviewBody view={view} name={item.name} mimeType={item.mimeType} />
      ) : null}
      {(pdf || page > 1) && (
        <div className="page-controls">
          <button
            aria-label={t('files.prev')}
            disabled={page === 1}
            onClick={() => setPage(page - 1)}
          >
            <ChevronLeft size={17} />
          </button>
          {t('files.page', { n: page })}
          <button aria-label={t('files.next')} disabled={!pdf} onClick={() => setPage(page + 1)}>
            <ChevronRight size={17} />
          </button>
        </div>
      )}
      {allowDownload && view?.downloadAllowed && (
        <a
          className="drive-btn"
          href={'/api/v1/drive/files/' + encodeURIComponent(item.id) + '/download'}
        >
          <Download size={16} />
          {t('transfer.download')}
        </a>
      )}
      {view && (!allowDownload || !view.downloadAllowed) && <small>{t('files.restricted')}</small>}
    </>
  );
}

export function description(item: Item, language: string, t: (s: string) => string) {
  return {
    kind: item.kind === 'folder' ? t('files.folder') : kind(item) || t('files.file'),
    size: size(item.sizeBytes, language),
    modified: new Intl.DateTimeFormat(language === 'ko' ? 'ko-KR' : 'en-US', {
      year: 'numeric',
      month: '2-digit',
      day: '2-digit',
    }).format(new Date(item.updatedAt)),
    sharing: t(item.shared ? 'files.shared' : 'files.private'),
  };
}

export function Details({
  scope,
  item,
  close,
  edit,
  remove,
  share,
  publicLink,
  editText,
}: {
  scope: Scope;
  item: Item;
  close: () => void;
  edit: (task: Task) => void;
  remove: () => void;
  share: () => void;
  publicLink: () => void;
  editText?: () => void;
}) {
  const { t, i18n } = useTranslation();
  const [overlay, setOverlay] = useState(() => matchMedia('(max-width:1199px)').matches);
  useEffect(() => {
    const mq = matchMedia('(max-width:1199px)');
    const update = () => setOverlay(mq.matches);
    mq.addEventListener('change', update);
    return () => mq.removeEventListener('change', update);
  }, []);
  const folder = item.kind === 'folder';
  const content = (
    <div className="drive-detail">
      <div className="drive-preview">
        {item.documentId ? (
          <Link className="drive-btn" to={'/docs/' + item.documentId}>
            {i18n.language === 'en' ? 'Open in Naru Docs' : '나루닥스로 열기'}
          </Link>
        ) : folder ? (
          <Icon item={item} width={62} />
        ) : (
          <Preview scope={scope} item={item} />
        )}
      </div>
      <h2>{item.name}</h2>
      <dl>
        {Object.entries(description(item, i18n.language, t)).map(([key, value]) => (
          <div key={key}>
            <dt>{t('files.' + key)}</dt>
            <dd>{value}</dd>
          </div>
        ))}
      </dl>
      {folder && (
        <div className="drive-controls">
          <button className="drive-btn" onClick={() => edit({ action: 'rename', item })}>
            <Pencil size={15} />
            {t('files.rename')}
          </button>
          <button className="drive-btn" onClick={() => edit({ action: 'move', item })}>
            <MoveRight size={15} />
            {t('files.move')}
          </button>
        </div>
      )}
      {!folder && (
        <div className="drive-controls file-actions">
          <button className="drive-btn" onClick={share}>
            <Users size={15} />
            {t('share.title')}
          </button>
          {!item.documentId && (
            <button className="drive-btn" onClick={publicLink}>
              <Link2 size={15} />
              {t('public.title')}
            </button>
          )}
          {!item.documentId && editText && (
            <button className="drive-btn" onClick={editText}>
              <Pencil size={15} />
              {t('share.edit')}
            </button>
          )}
        </div>
      )}
      <button className="drive-btn trash-action" onClick={remove}>
        <Trash2 size={15} />
        {t('transfer.remove')}
      </button>
    </div>
  );
  return overlay ? (
    <Modal title={t('files.details')} close={close}>
      {content}
    </Modal>
  ) : (
    <aside aria-label={t('files.details')} className="drive-aside">
      <button className="detail-close" aria-label={t('close')} onClick={close}>
        <X size={16} />
      </button>
      {content}
    </aside>
  );
}

export function PreviewBody({
  view,
  name,
  mimeType,
}: {
  view: View;
  name: string;
  mimeType: string | null;
}) {
  const { t } = useTranslation();
  const item = { kind: 'file' as const, name, mimeType };
  const pdf = view.renderMode === 'pdf_preview';
  const src = view.previewDataUrl;
  const converted =
    (pdf && src?.startsWith('data:image/png;base64,')) ||
    (view.renderMode === 'image_preview' && src?.startsWith('data:image/webp;base64,'));
  return (
    <>
      {' '}
      {view.renderMode === 'text_preview' ? (
        <>
          <pre>{view.previewText}</pre>
          {view.truncated && <small>{t('files.truncated')}</small>}
        </>
      ) : converted && src ? (
        <img alt={item.name} src={src} />
      ) : (
        <>
          <Icon item={item} width={48} />
          <small>{t('files.unsupported')}</small>
        </>
      )}
    </>
  );
}
