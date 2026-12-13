import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { useInfiniteQuery, useMutation, useQueryClient } from '@tanstack/react-query';
import { Link } from 'react-router-dom';
import { ArchiveRestore, Trash2 } from 'lucide-react';
import { ApiError, get, change } from '../api';
import { Feedback, Modal } from '../Common';
import { Icon } from './Details';
import { More } from './FolderDialog';
import { kind, size, type Item, type Scope, useDriveError } from './model';

type Deleted = Omit<Item, 'parentId' | 'updatedAt' | 'shared'> & {
  remainingCalendarDays: number;
  originalPath: string;
};
type Page = { items: Deleted[]; nextCursor: string | null };

export function ConfirmTrash({
  scope,
  item,
  close,
  done,
}: {
  scope: Scope;
  item: Item;
  close: () => void;
  done: () => void;
}) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const remove = useMutation({
    mutationFn: () =>
      change(scope.sessionId, '/drive/items/' + encodeURIComponent(item.id), { method: 'DELETE' }),
    onSuccess: () => {
      done();
      void client.invalidateQueries({ queryKey: ['drive', scope.sessionId] });
    },
  });
  useDriveError(remove.error, scope.expire);
  return (
    <Modal
      title={t('transfer.remove')}
      close={() => {
        if (!remove.isPending) close();
      }}
    >
      <p className="trash-question">{t('transfer.confirm', { name: item.name })}</p>
      <p className="transfer-hint">{t('transfer.trashInfo')}</p>
      {remove.error && <p role="alert">{t('failed')}</p>}
      <div className="drive-controls transfer-done">
        <button className="drive-btn" disabled={remove.isPending} onClick={close}>
          {t('files.cancel')}
        </button>
        <button
          className="drive-btn danger"
          disabled={remove.isPending}
          onClick={() => remove.mutate()}
        >
          <Trash2 size={16} />
          {t('transfer.remove')}
        </button>
      </div>
    </Modal>
  );
}

export function Trash({ scope }: { scope: Scope }) {
  const client = useQueryClient();
  const { t, i18n } = useTranslation();
  const [restored, setRestored] = useState<Item | null>(null);
  const query = useInfiniteQuery({
    queryKey: ['drive', scope.sessionId, 'trash'],
    initialPageParam: null as string | null,
    queryFn: ({ pageParam, signal }) =>
      get<Page>(
        '/drive/trash' + (pageParam ? '?cursor=' + encodeURIComponent(pageParam) : ''),
        signal,
      ),
    getNextPageParam: (page) => page.nextCursor,
    retry: false,
    gcTime: 0,
  });
  const restore = useMutation({
    mutationFn: async (id: string): Promise<Item> => {
      const res = await change(
        scope.sessionId,
        '/drive/trash/' + encodeURIComponent(id) + '/restore',
        { method: 'POST' },
      );
      return res.json();
    },
    onMutate: () => setRestored(null),
    onSuccess: (item) => setRestored(item),
    onSettled: () => client.invalidateQueries({ queryKey: ['drive', scope.sessionId] }),
  });
  useDriveError(query.error, scope.expire);
  useDriveError(restore.error, scope.expire);
  const items = query.data?.pages.flatMap((page) => page.items) ?? [];
  const error = restore.error instanceof ApiError ? restore.error.status : 0;
  return (
    <div className="drive-workspace">
      <div className="drive-toolbar">
        <h1>{t('files.trash')}</h1>
      </div>
      <p className="trash-hint">{t('transfer.trashInfo')}</p>
      {restored && (
        <p role="status" className="restored-item">
          {t('transfer.restored', { name: restored.name })}
          <Link
            to={
              restored.parentId
                ? '/drive?folder=' + encodeURIComponent(restored.parentId)
                : '/drive'
            }
          >
            {t(restored.parentId ? 'transfer.location' : 'files.my')}
          </Link>
        </p>
      )}
      {restore.error && (
        <p role="alert">
          {t(error === 409 ? 'files.duplicate' : error === 404 ? 'transfer.gone' : 'failed')}
        </p>
      )}
      {query.isPending ? (
        <Feedback text={t('loading')} />
      ) : query.isError && !query.isFetchNextPageError ? (
        <Feedback text={t('files.listError')} retry={() => void query.refetch()} />
      ) : !items.length ? (
        <div className="drive-empty">
          <Trash2 size={42} strokeWidth={1.3} />
          {t('transfer.empty')}
        </div>
      ) : (
        <div className="drive-list trash-list">
          <table aria-label={t('files.trash')}>
            <thead>
              <tr>
                {[
                  'files.name',
                  'files.kind',
                  'files.size',
                  'transfer.left',
                  'transfer.original',
                ].map((label) => (
                  <th key={label}>{t(label)}</th>
                ))}
                <th>
                  <span className="sr-only">{t('transfer.restore')}</span>
                </th>
              </tr>
            </thead>
            <tbody>
              {items.map((item) => {
                const days = t('transfer.days', { count: item.remainingCalendarDays });
                const type =
                  item.kind === 'folder' ? t('files.folder') : kind(item) || t('files.file');
                return (
                  <tr key={item.id}>
                    <td>
                      <div className="item-name" title={item.name}>
                        <Icon item={item} />
                        <span>{item.name}</span>
                      </div>
                      <small>
                        {type} · {days} · {item.originalPath}
                      </small>
                    </td>
                    <td>{type}</td>
                    <td>{size(item.sizeBytes, i18n.language)}</td>
                    <td>{days}</td>
                    <td>{item.originalPath}</td>
                    <td>
                      <button
                        title={t('transfer.restore')}
                        aria-label={t('transfer.restoreName', { name: item.name })}
                        disabled={restore.isPending}
                        onClick={() => restore.mutate(item.id)}
                      >
                        <ArchiveRestore size={18} />
                      </button>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
          <More query={query} />
        </div>
      )}
    </div>
  );
}
