import { useState, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { Link, useSearchParams } from 'react-router-dom';
import { ChevronRight, Ellipsis, FolderOpen, FolderPlus, House, Upload } from 'lucide-react';
import { FileRow } from './FileRow';
import { Feedback } from '../Common';
import { ApiError } from '../api';
import { type DriveScope, useFolder } from './model';
import { Icon, Details, description } from './Details';
import { FolderDialog, More, type Task } from './FolderDialog';
import { ConfirmTrash, Trash } from './Trash';
import { UploadDialog } from './UploadDialog';
import { Shared, TextEditor, supportsEdit } from './Shared';
import { ShareDialog } from './ShareDialog';
import { LinkDialog } from './LinkDialog';
import './drive.css';
import './sharing.css';

const path = (id: string) => '/drive?folder=' + encodeURIComponent(id);

export function Drive({ services, ...scope }: DriveScope & { services: ReactNode }) {
  const { t } = useTranslation();
  const [params] = useSearchParams();
  const shared = params.get('tab') === 'shared';
  const trash = params.get('tab') === 'trash';
  return (
    <>
      <nav className="drive-sidebar" aria-label={t('switcher')}>
        <Link to="/" aria-label={t('back')}>
          <House size={20} />
          {t('home')}
        </Link>
        <hr />
        {services}
      </nav>
      <section className="drive-body" aria-label={t('drive')}>
        <div className="drive-tabs">
          <Link to="/drive" aria-current={trash || shared ? undefined : 'page'}>
            {t('files.my')}
          </Link>
          <Link to="/drive?tab=shared" aria-current={shared ? 'page' : undefined}>
            {t('files.received')}
          </Link>
          <Link to="/drive?tab=trash" aria-current={trash ? 'page' : undefined}>
            {t('files.trash')}
          </Link>
        </div>
        {trash ? (
          <Trash scope={scope} />
        ) : shared ? (
          <Shared scope={scope} />
        ) : (
          <Items scope={scope} />
        )}
      </section>
    </>
  );
}

function Items({ scope }: { scope: DriveScope }) {
  const [params] = useSearchParams();
  const { t, i18n } = useTranslation();
  const [panel, setPanel] = useState<'share' | 'text' | 'link' | null>(null);
  const [uploading, showUpload] = useState(false);
  const [removing, showRemove] = useState(false);
  const parent = params.get('folder') || null;
  const { items, crumbs, query } = useFolder(scope, parent);
  const [selection, select] = useState<string | null>(null);
  const [task, setTask] = useState<Task | null>(null);
  const [notice, setNotice] = useState('');
  const selected = items.find((f) => f.id === selection);
  const failed = query.isError && !query.isFetchNextPageError;
  const status = query.error instanceof ApiError ? query.error.status : 0;
  const blocks = ['kind', 'size', 'modified', 'sharing'];
  const root = t('files.my');
  const title = crumbs.at(-1)?.name ?? root;
  return (
    <>
      <div className="drive-workspace">
        {query.isPending ? (
          <Feedback text={t('loading')} />
        ) : failed ? (
          <div className="feedback">
            <Feedback
              text={t(
                status === 404 ? 'files.missing' : status === 403 ? 'denied' : 'files.listError',
              )}
              retry={() => void query.refetch()}
            />
            {parent && <Link to="/drive">{root}</Link>}
          </div>
        ) : (
          <>
            <nav className="drive-path" aria-label={t('files.path')}>
              <Link to="/drive">{root}</Link>
              {crumbs.map((c) => (
                <Link key={c.id} to={path(c.id)}>
                  <ChevronRight size={14} />
                  {c.name}
                </Link>
              ))}
            </nav>
            <div className="drive-toolbar">
              <h1>{title}</h1>
              <div className="drive-controls">
                <button
                  className="drive-btn"
                  onClick={() => {
                    setNotice('');
                    setTask({ action: 'create' });
                  }}
                >
                  <FolderPlus size={17} />
                  {t('files.create')}
                </button>
                <button
                  className="drive-btn primary"
                  onClick={() => {
                    select(null);
                    setNotice('');
                    showUpload(true);
                  }}
                >
                  <Upload size={17} />
                  {t('files.upload')}
                </button>
              </div>
            </div>
            <div role="status" className="drive-notice">
              {notice && t(notice)}
            </div>
            <div className="drive-split">
              <div className="drive-list">
                <table aria-label={title}>
                  <thead>
                    <tr>
                      <th>{t('files.name')}</th>
                      {blocks.map((key) => (
                        <th key={key}>{t('files.' + key)}</th>
                      ))}
                      <th>
                        <span className="sr-only">{t('files.details')}</span>
                      </th>
                    </tr>
                  </thead>
                  <tbody>
                    {items.map((item) => {
                      const info = description(item, i18n.language, t);
                      const folder = item.kind === 'folder';
                      const active = item.id === selection;
                      const name = (
                        <>
                          <Icon item={item} />
                          <span>{item.name}</span>
                        </>
                      );
                      const show = () => {
                        setNotice('');
                        select(item.id);
                      };
                      return (
                        <FileRow
                          key={item.id}
                          item={item}
                          active={active}
                          scope={scope}
                          onClick={show}
                          name={
                            folder || item.documentId ? (
                              <Link
                                className="item-name"
                                to={item.documentId ? '/docs/' + item.documentId : path(item.id)}
                                onClick={(e) => e.stopPropagation()}
                              >
                                {name}
                              </Link>
                            ) : (
                              <button className="item-name" aria-pressed={active}>
                                {name}
                              </button>
                            )
                          }
                          summary={
                            info.kind +
                            ' · ' +
                            info.modified +
                            (item.shared ? ' · ' + info.sharing : '')
                          }
                        >
                          <td>{info.kind}</td>
                          <td>{info.size}</td>
                          <td>{info.modified}</td>
                          <td>
                            {item.shared ? (
                              <span className="drive-badge">{info.sharing}</span>
                            ) : (
                              '—'
                            )}
                          </td>
                          <td>
                            <button aria-label={t('files.openDetails', { name: item.name })}>
                              <Ellipsis size={19} />
                            </button>
                          </td>
                        </FileRow>
                      );
                    })}
                  </tbody>
                </table>
                {!items.length && (
                  <div className="drive-empty">
                    <FolderOpen size={46} strokeWidth={1.25} />
                    {t(parent ? 'files.emptyFolder' : 'files.emptyDrive')}
                  </div>
                )}
                <More query={query} />
              </div>
              {selected && !panel && (
                <Details
                  scope={scope}
                  key={selected.id}
                  item={selected}
                  close={() => select(null)}
                  edit={setTask}
                  share={() => setPanel('share')}
                  publicLink={() => setPanel('link')}
                  editText={supportsEdit(selected) ? () => setPanel('text') : undefined}
                  remove={() => showRemove(true)}
                />
              )}
            </div>
          </>
        )}
      </div>
      {selected && panel === 'share' && (
        <ShareDialog item={selected} scope={scope} close={() => setPanel(null)} />
      )}
      {selected && panel === 'link' && (
        <LinkDialog item={selected} scope={scope} close={() => setPanel(null)} />
      )}
      {selected && panel === 'text' && (
        <TextEditor item={selected} scope={scope} close={() => setPanel(null)} />
      )}
      {uploading && <UploadDialog scope={scope} parent={parent} close={() => showUpload(false)} />}
      {removing && selected && (
        <ConfirmTrash
          scope={scope}
          item={selected}
          close={() => showRemove(false)}
          done={() => {
            select(null);
            showRemove(false);
            setNotice('transfer.removed');
          }}
        />
      )}
      {task && (
        <FolderDialog
          scope={scope}
          task={task}
          parent={parent}
          close={() => setTask(null)}
          done={() => {
            setNotice(
              { create: 'files.created', move: 'files.moved', rename: 'files.renamed' }[
                task.action
              ],
            );
            setTask(null);
            select(null);
          }}
        />
      )}
    </>
  );
}
