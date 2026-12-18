import { useNavigate } from 'react-router-dom';
import { useState, useEffect } from 'react';
import { useTranslation } from 'react-i18next';
import { useInfiniteQuery, useQuery, useMutation, useQueryClient } from '@tanstack/react-query';
import { FilePenLine, Download, Eye, Users } from 'lucide-react';
import { DocumentView } from './DocumentView';
import { FileRow } from './FileRow';
import { Feedback, Modal } from '../Common';
import { get, change, ApiError } from '../api';
import { type Item, type Scope, type DriveScope, useDriveError } from './model';
import { Icon, Preview, description } from './Details';
import { More } from './FolderDialog';

type Received = Omit<Item, 'kind' | 'parentId' | 'id' | 'shared'> & {
  fileId: string;
  ownerName: string;
  effectiveRole: 'view' | 'edit';
  downloadAllowed: boolean;
  canEdit: boolean;
  retainedView: boolean;
};
type Page = { items: Received[]; nextCursor: string | null };
type Content = { currentRevisionId: string; revisionNo: number; contentText: string };
type Saved = {
  outcome: 'updated' | 'conflict_copy_created';
  file: Item;
  revisionNo: number;
  revisionId: string;
};

function asItem(file: Received): Item {
  return { ...file, id: file.fileId, kind: 'file', parentId: null, shared: true };
}
export function supportsEdit(file: Item) {
  return (
    !file.documentId &&
    !file.isLitpageDoc &&
    (file.sizeBytes ?? 0) < 2 * 1024 * 1024 &&
    /^(text\/|application\/(json|xml)(;|$))/i.test(file.mimeType ?? '')
  );
}
function limitedView(file: Received) {
  return file.retainedView || (file.effectiveRole === 'view' && !file.downloadAllowed);
}

function editable(file: Received) {
  return (
    file.effectiveRole === 'edit' &&
    file.canEdit &&
    file.downloadAllowed &&
    supportsEdit(asItem(file))
  );
}

export function Shared({ scope }: { scope: DriveScope }) {
  const { t, i18n } = useTranslation();
  const navigate = useNavigate();
  const [id, select] = useState<string | null>(null);
  const query = useInfiniteQuery({
    queryKey: ['drive', scope.sessionId, 'received'],
    initialPageParam: null as string | null,
    queryFn: ({ pageParam, signal }) => {
      const params = new URLSearchParams();
      if (pageParam) params.set('cursor', pageParam);
      if (id) params.set('poll', 'true');
      return get<Page>('/drive/shared-with-me' + (params.size ? '?' + params : ''), signal);
    },
    getNextPageParam: (p) => p.nextCursor,
    gcTime: 0,
    retry: false,
    refetchInterval: id ? 30000 : false,
  });
  useDriveError(query.error, scope.expire);
  const files = query.data?.pages.flatMap((p) => p.items) ?? [];
  const failed = query.isError && !query.isFetchNextPageError;
  // 목록 갱신 중 일시적인 통신 오류로 미저장 본문을 잃지 않도록 한다.
  const denied = query.error instanceof ApiError && [401, 403, 404].includes(query.error.status);
  const selected = files.find((f) => f.fileId === id);
  useEffect(() => {
    if (id && query.isSuccess && (!selected || (selected.documentId && !limitedView(selected))))
      select(null);
  }, [id, query.isSuccess, selected]);
  return (
    <div className="drive-workspace">
      <div className="drive-toolbar">
        <h1>{t('files.received')}</h1>
      </div>
      {query.isPending ? (
        <Feedback text={t('loading')} />
      ) : failed ? (
        <Feedback text={t('files.listError')} retry={() => void query.refetch()} />
      ) : !files.length ? (
        <div className="drive-empty">
          <Users size={44} strokeWidth={1.3} />
          {t('share.empty')}
        </div>
      ) : (
        <div className="drive-list received-list">
          <table aria-label={t('files.received')}>
            <thead>
              <tr>
                {[
                  'files.name',
                  'share.owner',
                  'files.size',
                  'files.modified',
                  'share.role',
                  'share.open',
                ].map((k) => (
                  <th key={k}>{t(k)}</th>
                ))}
              </tr>
            </thead>
            <tbody>
              {files.map((file) => {
                const item = asItem(file);
                const info = description(item, i18n.language, t);
                const edit = editable(file);
                const Action = edit ? FilePenLine : Eye;
                return (
                  <FileRow
                    key={file.fileId}
                    item={item}
                    scope={scope}
                    canOpen={file.downloadAllowed}
                    onClick={() =>
                      file.documentId && !limitedView(file)
                        ? navigate('/docs/' + file.documentId)
                        : select(file.fileId)
                    }
                    active={file.fileId === id}
                    name={
                      <button className="item-name">
                        <Icon item={item} />
                        <span>{file.name}</span>
                      </button>
                    }
                    summary={
                      file.ownerName +
                      ' · ' +
                      t('share.' + file.effectiveRole) +
                      ' · ' +
                      info.modified
                    }
                  >
                    <td>{file.ownerName}</td>
                    <td>{info.size}</td>
                    <td>{info.modified}</td>
                    <td>
                      <span className="drive-badge">{t('share.' + file.effectiveRole)}</span>
                    </td>
                    <td>
                      <button aria-label={t(edit ? 'share.edit' : 'share.view') + ' ' + file.name}>
                        <Action size={17} />
                      </button>
                    </td>
                  </FileRow>
                );
              })}
            </tbody>
          </table>
          <More query={query} />
        </div>
      )}
      {!denied &&
        selected &&
        (selected.documentId ? (
          limitedView(selected) && (
            <Modal title={t('public.viewOnly')} close={() => select(null)}>
              {scope.docsVisible ? (
                <DocumentView
                  key={scope.sessionId + selected.documentId + String(selected.retainedView)}
                  retained={selected.retainedView}
                  scope={scope}
                  documentId={selected.documentId}
                />
              ) : (
                <Feedback
                  text={t(selected.retainedView ? 'share.retainedDenied' : 'share.screenDenied')}
                />
              )}
            </Modal>
          )
        ) : editable(selected) ? (
          <TextEditor key={id} scope={scope} item={asItem(selected)} close={() => select(null)} />
        ) : (
          <Modal title={t('share.view')} close={() => select(null)}>
            <div className="shared-view">
              <div className="share-file">
                <Icon item={asItem(selected)} />
                {selected.name}
              </div>
              {selected.canEdit && <p>{t('share.previewOnly')}</p>}
              <div className="drive-preview">
                <Preview
                  scope={scope}
                  item={asItem(selected)}
                  allowDownload={selected.downloadAllowed}
                />
              </div>
            </div>
          </Modal>
        ))}
    </div>
  );
}

export function TextEditor({
  scope,
  item,
  close,
}: {
  scope: Scope;
  item: Item;
  close: () => void;
}) {
  const { t } = useTranslation();
  const cache = useQueryClient();
  const path = '/drive/files/' + encodeURIComponent(item.id);
  const data = useQuery({
    queryKey: ['drive', scope.sessionId, 'edit', item.id],
    queryFn: ({ signal }) => get<Content>(path + '/edit-content', signal),
    retry: false,
    gcTime: 0,
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
  });
  const [draft, setDraft] = useState<string | null>(null);
  const [discard, setDiscard] = useState(false);
  const save = useMutation({
    mutationFn: async ({ base, text }: { base: string; text: string }): Promise<Saved> => {
      const body = JSON.stringify({ expectedRevisionId: base, contentText: text });
      if (new Blob([body]).size > 2 * 1024 * 1024) throw new ApiError(413, 'TOO_LARGE');
      return (
        await change(scope.sessionId, path + '/revisions', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body,
        })
      ).json();
    },
    onSuccess: (saved, { text }) => {
      setDraft(null);
      if (saved.outcome === 'updated')
        cache.setQueryData(['drive', scope.sessionId, 'edit', item.id], {
          currentRevisionId: saved.revisionId,
          revisionNo: saved.revisionNo,
          contentText: text,
        });
      for (const type of ['items', 'view', 'received'])
        void cache.invalidateQueries({ queryKey: ['drive', scope.sessionId, type] });
    },
    gcTime: 0,
  });
  useDriveError(data.error, scope.expire);
  useDriveError(save.error, scope.expire);
  const copy = save.data?.outcome === 'conflict_copy_created' ? save.data.file : null;
  const blocked = save.error instanceof ApiError && [403, 404].includes(save.error.status);
  const dirty = draft !== null && draft !== data.data?.contentText && !blocked;
  useEffect(() => {
    if (!dirty) return;
    const warn = (e: BeforeUnloadEvent) => e.preventDefault();
    window.addEventListener('beforeunload', warn);
    return () => window.removeEventListener('beforeunload', warn);
  }, [dirty]);
  return (
    <Modal
      title={t('share.text')}
      close={() => {
        if (!save.isPending) {
          if (dirty) setDiscard(true);
          else close();
        }
      }}
    >
      <div className="text-edit">
        <div className="share-file">
          <Icon item={item} />
          {item.name}
        </div>
        {data.isPending ? (
          <Feedback text={t('loading')} />
        ) : data.error instanceof ApiError && data.error.code === 'UNSUPPORTED_EDIT_FORMAT' ? (
          <div className="drive-preview">
            <Preview scope={scope} item={item} />
          </div>
        ) : blocked || data.isError || !data.data ? (
          <Feedback text={t('share.inaccessible')} />
        ) : copy ? (
          <p role="status">{t('share.conflict', { name: copy.name })}</p>
        ) : (
          <>
            <textarea
              aria-label={t('share.body')}
              value={draft ?? data.data.contentText}
              readOnly={save.isPending}
              spellCheck={false}
              onChange={(e) => {
                setDraft(e.target.value);
                setDiscard(false);
                save.reset();
              }}
            />
            {save.isError && (
              <p role="alert">
                {t(
                  save.error instanceof ApiError && save.error.status === 413
                    ? 'share.large'
                    : 'failed',
                )}
              </p>
            )}
            {discard ? (
              <div className="grant-buttons">
                <span>{t('share.discard')}</span>
                <button className="drive-btn" onClick={() => setDiscard(false)}>
                  {t('files.cancel')}
                </button>
                <button className="drive-btn danger" onClick={close}>
                  {t('share.leave')}
                </button>
              </div>
            ) : (
              <div className="grant-buttons">
                <span role="status">
                  {save.isSuccess
                    ? t('share.saved')
                    : t('share.version', { n: data.data.revisionNo })}
                </span>
                <a
                  className="drive-btn"
                  href={'/api/v1' + path + '/download'}
                  aria-label={t('transfer.download')}
                >
                  <Download size={16} />
                </a>
                <button
                  className="drive-btn primary"
                  onClick={() => save.mutate({ base: data.data.currentRevisionId, text: draft! })}
                  disabled={!dirty || !draft || save.isPending}
                >
                  {t('files.save')}
                </button>
              </div>
            )}
          </>
        )}
      </div>
    </Modal>
  );
}
