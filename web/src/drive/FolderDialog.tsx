import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { ChevronRight, Folder } from 'lucide-react';
import { Modal, Feedback } from '../Common';
import { ApiError, saveFolder } from '../api';
import { type Item, type Scope, useDriveError, useFolder } from './model';

export type Task = { action: 'create' } | { action: 'move' | 'rename'; item: Item };
export function More({
  query,
}: {
  query: Pick<
    ReturnType<typeof useFolder>['query'],
    'hasNextPage' | 'isFetching' | 'isFetchingNextPage' | 'isFetchNextPageError'
  > & { fetchNextPage: () => Promise<unknown> };
}) {
  const { t } = useTranslation();
  return query.hasNextPage ? (
    <div className="load-more">
      {query.isFetchNextPageError && <span role="alert">{t('files.listError')}</span>}
      <button
        className="drive-btn"
        disabled={query.isFetching}
        onClick={() => void query.fetchNextPage()}
        type="button"
      >
        {t(
          query.isFetchingNextPage
            ? 'loading'
            : query.isFetchNextPageError
              ? 'retry'
              : 'files.more',
        )}
      </button>
    </div>
  ) : null;
}

function Destination({
  scope,
  item,
  busy,
  submit,
}: {
  scope: Scope;
  item: Item;
  busy: boolean;
  submit: (id: string | null) => void;
}) {
  const { t } = useTranslation();
  const [target, setTarget] = useState<string | null>(item.parentId);
  const { query, crumbs, items } = useFolder(scope, target);
  const folders = items.filter((f) => f.kind === 'folder');
  const invalid = target === item.parentId || crumbs.some((c) => c.id === item.id);
  return (
    <>
      <p>{item.name}</p>
      <nav className="drive-path" aria-label={t('files.destination')}>
        <button onClick={() => setTarget(null)}>{t('files.my')}</button>
        {crumbs.map((c) => (
          <button key={c.id} onClick={() => setTarget(c.id)}>
            <ChevronRight size={14} />
            {c.name}
          </button>
        ))}
      </nav>
      {query.isPending ? (
        <Feedback text={t('loading')} />
      ) : query.isError && !query.isFetchNextPageError ? (
        <Feedback text={t('files.listError')} retry={() => void query.refetch()} />
      ) : (
        <div className="destinations">
          {folders.map((f) => (
            <button key={f.id} disabled={busy || f.id === item.id} onClick={() => setTarget(f.id)}>
              <Folder size={18} />
              {f.name}
            </button>
          ))}
          {!folders.length && !query.hasNextPage && <p>{t('files.noFolders')}</p>}
          <More query={query} />
        </div>
      )}
      <button
        className="drive-btn primary"
        disabled={busy || invalid || !query.isSuccess}
        onClick={() => submit(target)}
      >
        {t('files.moveHere')}
      </button>
    </>
  );
}

export function FolderDialog({
  scope,
  parent,
  task,
  close,
  done,
}: {
  scope: Scope;
  parent: string | null;
  task: Task;
  close: () => void;
  done: () => void;
}) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const [name, setName] = useState(task.action === 'rename' ? task.item.name : '');
  const save = useMutation({
    mutationFn: (change: { name?: string; parentId?: string | null }) =>
      saveFolder(scope.sessionId, task.action === 'create' ? undefined : task.item.id, change),
    onSuccess: async () => {
      await client.invalidateQueries({ queryKey: ['drive', scope.sessionId, 'items'] });
      done();
    },
  });
  useDriveError(save.error, scope.expire);
  const error = save.error instanceof ApiError ? save.error.code : '';
  const message =
    error === 'INVALID_ENTRY_NAME'
      ? 'files.invalid'
      : error === 'INVALID_FOLDER_MOVE'
        ? 'files.invalidMove'
        : error === 'ITEM_NAME_CONFLICT'
          ? 'files.duplicate'
          : error === 'FOLDER_NOT_FOUND'
            ? 'files.missing'
            : 'failed';
  const busy = save.isPending;
  return (
    <Modal
      title={t('files.' + task.action)}
      close={() => {
        if (!busy) close();
      }}
    >
      <div className="folder-dialog">
        {task.action === 'move' ? (
          <Destination
            scope={scope}
            item={task.item}
            busy={busy}
            submit={(parentId) => save.mutate({ parentId })}
          />
        ) : (
          <form
            onSubmit={(e) => {
              e.preventDefault();
              if (!busy && name.trim())
                save.mutate(
                  task.action === 'create'
                    ? { name: name.trim(), parentId: parent }
                    : { name: name.trim() },
                );
            }}
          >
            <label>
              {t('files.folderName')}
              <input
                autoFocus
                value={name}
                disabled={busy}
                onFocus={(e) => e.target.select()}
                onChange={(e) => setName(e.target.value)}
              />
            </label>
            <div className="drive-controls">
              <button className="drive-btn" disabled={busy} onClick={close} type="button">
                {t('files.cancel')}
              </button>
              <button
                className="drive-btn primary"
                disabled={
                  busy ||
                  !name.trim() ||
                  (task.action === 'rename' && name.trim() === task.item.name)
                }
              >
                {t(task.action === 'create' ? 'files.make' : 'files.save')}
              </button>
            </div>
          </form>
        )}
        {save.isError && <p role="alert">{t(message)}</p>}
      </div>
    </Modal>
  );
}
