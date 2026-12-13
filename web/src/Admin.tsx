import { useState } from 'react';
import { Link, useLocation } from 'react-router-dom';
import { useTranslation } from 'react-i18next';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import {
  Users,
  LayoutGrid,
  FolderTree,
  Plus,
  ChevronLeft,
  ChevronRight,
  Pencil,
  Trash2,
} from 'lucide-react';
import { Feedback, Modal } from './Common';
import { ApiError, change, get } from './api';
import { type Scope, useDriveError } from './drive/model';
import './admin.css';

type Member = { memberId: string; effectiveName: string; email: string; suspended: boolean };
type Service = { id: string; name: string; slug: string; visible: boolean; categoryId: string };
type Category = { id: string; name: string; assignedServiceCount: number };
type Operation = {
  title: string;
  detail?: string;
  path: string;
  method: 'PUT' | 'POST' | 'PATCH' | 'DELETE';
  data?: object;
  name?: string;
  blocked?: boolean;
};
type List<T> = { items: T[] };
type Members = List<Member> & { totalPages: number; totalCount: number };
const prefix = '/admin/';
function useAdminData<T>(scope: Scope, path: string, enabled: boolean) {
  const result = useQuery({
    queryKey: ['admin', scope.sessionId, path],
    queryFn: ({ signal }) => get<T>(prefix + path, signal),
    enabled,
    retry: false,
    gcTime: 0,
  });
  useDriveError(result.error, scope.expire);
  return result;
}
export default function Admin(scope: Scope) {
  const { t, i18n } = useTranslation();
  const l = (ko: string, en: string) => (i18n.language === 'en' ? en : ko);
  const tabs = [
    { id: 'members', name: l('회원', 'Members'), icon: Users },
    { id: 'services', name: l('서비스', 'Services'), icon: LayoutGrid },
    { id: 'categories', name: l('카테고리', 'Categories'), icon: FolderTree },
  ];
  const tab = useLocation().pathname.split('/')[2] || 'members';
  const [page, setPage] = useState(1);
  const [op, setOp] = useState<Operation>();
  const [name, setName] = useState('');
  const client = useQueryClient();
  const people = useAdminData<Members>(scope, 'members?page=' + page, tab === 'members');
  const services = useAdminData<List<Service>>(scope, 'services', tab === 'services');
  const categories = useAdminData<List<Category>>(scope, 'categories', tab === 'categories');
  const assignments = useAdminData<List<Service>>(
    scope,
    'service-assignments',
    tab === 'categories',
  );
  const current =
    tab === 'members' ? [people] : tab === 'services' ? [services] : [categories, assignments];
  const save = useMutation({
    mutationFn: ({ method, path, data }: Operation) =>
      change(scope.sessionId, prefix + path, {
        method,
        headers: data ? { 'Content-Type': 'application/json' } : undefined,
        body: data ? JSON.stringify(data) : undefined,
      }),
    onSuccess: async () => {
      await Promise.all(
        ['admin', 'catalog'].map((key) =>
          client.invalidateQueries({ queryKey: [key, scope.sessionId] }),
        ),
      );
      setOp(undefined);
    },
    onError: () => void client.invalidateQueries({ queryKey: ['admin', scope.sessionId] }),
  });
  useDriveError(save.error, scope.expire);
  const open = (action: Operation) => {
    save.reset();
    setName(action.name ?? '');
    setOp(action);
  };
  const close = () => {
    if (!save.isPending) {
      save.reset();
      setOp(undefined);
    }
  };
  const error = current.find((q) => q.isError)?.error || save.error;
  const denied = error instanceof ApiError && error.status === 403;
  const code = save.error instanceof ApiError ? save.error.code : '';
  const blocked = op?.blocked || code === 'CATEGORY_HAS_ASSIGNED_SERVICES';
  const removal = l(
    '배정된 서비스를 다른 카테고리로 옮긴 뒤 삭제해 주세요.',
    'Move all assigned services before deleting this category.',
  );
  const problem =
    code === 'CATEGORY_NAME_CONFLICT'
      ? l('이미 사용 중인 이름입니다.', 'This name is in use.')
      : code === 'CANNOT_SUSPEND_SELF'
        ? l('본인 계정은 정지할 수 없습니다.', 'You cannot suspend your own account.')
        : t('failed');
  const pages = Math.max(1, people.data?.totalPages ?? 1);
  const docsShown = services.data?.items.some((s) => s.slug === 'naru-docs' && s.visible);
  const add = l('카테고리 추가', 'Add category');
  const rename = l('이름 변경', 'Rename');
  const remove = l('카테고리 삭제', 'Delete category');
  const list = categories.data?.items ?? [];
  if (denied) return <Feedback text={t('denied')} />;
  return (
    <section className="manage">
      <div className="manage-top">
        <h1>{t('admin')}</h1>
        <nav aria-label={t('admin')}>
          {tabs.map(({ id, name, icon: Icon }) => (
            <Link key={id} to={prefix + id} aria-current={tab === id ? 'page' : undefined}>
              <Icon size={17} />
              {name}
            </Link>
          ))}
        </nav>
      </div>
      <div className="manage-body">
        {current.some((q) => q.isError) ? (
          <Feedback text={t('failed')} retry={() => current.forEach((q) => void q.refetch())} />
        ) : current.some((q) => q.isPending) ? (
          <Feedback text={t('loading')} />
        ) : tab === 'members' && people.data ? (
          <>
            <h2>
              {l('회원 관리', 'Members')} <small>{people.data.totalCount}</small>
            </h2>
            <table>
              <thead>
                <tr>
                  <th>{l('표시 이름', 'Name')}</th>
                  <th>{l('이메일', 'Email')}</th>
                  <th>{l('정지 여부', 'Status')}</th>
                </tr>
              </thead>
              <tbody>
                {people.data.items.map((m) => {
                  const title = m.suspended
                    ? l('정지 해제', 'Unsuspend')
                    : l('회원 정지', 'Suspend member');
                  const action: Operation = {
                    title,
                    detail: l(
                      m.effectiveName + ' 님의 서비스 이용을 정지할까요? 최대 5분 안에 적용됩니다.',
                      'Suspend ' + m.effectiveName + '? This takes effect within five minutes.',
                    ),
                    method: 'PUT',
                    path: 'members/' + m.memberId + '/suspension',
                    data: { suspended: !m.suspended },
                  };
                  return (
                    <tr key={m.memberId}>
                      <td>
                        <strong>{m.effectiveName}</strong>
                      </td>
                      <td>{m.email}</td>
                      <td>
                        <div className="manage-state">
                          <span data-muted={m.suspended}>
                            {m.suspended ? l('정지됨', 'Suspended') : l('활동 중', 'Active')}
                          </span>
                          <button
                            className="drive-btn"
                            disabled={save.isPending}
                            onClick={() => {
                              if (m.suspended) {
                                save.reset();
                                save.mutate(action);
                              } else open(action);
                            }}
                          >
                            {m.suspended ? title : l('정지', 'Suspend')}
                          </button>
                        </div>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
            {!people.data.items.length && <p>{l('회원이 없습니다.', 'No members.')}</p>}
            <div className="manage-pages">
              <button
                aria-label={t('files.prev')}
                disabled={page <= 1}
                onClick={() => setPage(page - 1)}
              >
                <ChevronLeft size={18} />
              </button>
              {page} / {pages}
              <button
                aria-label={t('files.next')}
                disabled={page >= pages}
                onClick={() => setPage(page + 1)}
              >
                <ChevronRight size={18} />
              </button>
            </div>
          </>
        ) : tab === 'services' ? (
          <>
            <h2>{l('서비스 노출 관리', 'Service visibility')}</h2>
            <table>
              <thead>
                <tr>
                  <th>{l('서비스 이름', 'Service name')}</th>
                  <th>{l('노출 상태', 'Visibility')}</th>
                </tr>
              </thead>
              <tbody>
                {services.data?.items.map((s) => {
                  const title = s.visible
                    ? l('서비스 숨기기', 'Hide service')
                    : l('서비스 노출', 'Show service');
                  return (
                    <tr key={s.id}>
                      <td>
                        <strong>{s.name}</strong>
                        {s.slug === 'litpage' && docsShown && s.visible && (
                          <small>
                            {l(
                              '나루닥스 사용 중에는 홈에서 숨김',
                              'Hidden on Home while Naru Docs is active',
                            )}
                          </small>
                        )}
                      </td>
                      <td>
                        <div className="manage-state">
                          <span data-muted={!s.visible}>
                            {s.visible ? l('노출', 'Visible') : l('숨김', 'Hidden')}
                          </span>
                          <button
                            role="switch"
                            aria-label={s.name}
                            aria-checked={s.visible}
                            onClick={() =>
                              open({
                                title,
                                detail: s.visible
                                  ? l(
                                      s.name +
                                        ' 서비스를 숨길까요? 기존 드라이브 파일은 유지됩니다.',
                                      'Hide ' + s.name + '? Drive files will be kept.',
                                    )
                                  : l(
                                      s.name + ' 서비스를 모든 회원에게 공개할까요?',
                                      'Show ' + s.name + ' to all members?',
                                    ),
                                method: 'PUT',
                                path: 'services/' + s.id + '/visibility',
                                data: { visible: !s.visible },
                              })
                            }
                          />
                        </div>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </>
        ) : (
          <>
            <div className="manage-heading">
              <h2>{l('카테고리 관리', 'Categories')}</h2>
              <button
                className="drive-btn primary"
                onClick={() => open({ title: add, name: '', method: 'POST', path: 'categories' })}
              >
                <Plus size={16} />
                {add}
              </button>
            </div>
            {list.map((c) => (
              <div className="manage-row" key={c.id}>
                <strong>{c.name}</strong>
                <small>
                  {l(
                    '서비스 ' + c.assignedServiceCount + '개',
                    c.assignedServiceCount + ' services',
                  )}
                </small>
                <button
                  aria-label={c.name + ' ' + rename}
                  onClick={() =>
                    open({
                      title: rename,
                      name: c.name,
                      path: 'categories/' + c.id,
                      method: 'PATCH',
                    })
                  }
                >
                  <Pencil size={16} />
                </button>
                <button
                  aria-label={c.name + ' ' + remove}
                  onClick={() =>
                    open({
                      title: remove,
                      detail: l(c.name + ' 카테고리를 삭제할까요?', 'Delete ' + c.name + '?'),
                      blocked: c.assignedServiceCount > 0,
                      path: 'categories/' + c.id,
                      method: 'DELETE',
                    })
                  }
                >
                  <Trash2 size={16} />
                </button>
              </div>
            ))}
            <h2>{l('서비스 배정', 'Service assignments')}</h2>
            {assignments.data?.items.map((s) => (
              <label key={s.id} className="manage-row">
                <strong>{s.name}</strong>
                <select
                  value={s.categoryId}
                  disabled={save.isPending}
                  onChange={(e) => {
                    save.reset();
                    save.mutate({
                      title: s.name,
                      method: 'PUT',
                      path: 'services/' + s.id + '/category',
                      data: { categoryId: e.target.value },
                    });
                  }}
                >
                  {list.map((c) => (
                    <option key={c.id} value={c.id}>
                      {c.name}
                    </option>
                  ))}
                </select>
              </label>
            ))}
          </>
        )}
        {!op && save.isError && <p role="alert">{problem}</p>}
      </div>
      {op && (
        <Modal title={op.title} close={close}>
          <form
            className="manage-dialog"
            onSubmit={(e) => {
              e.preventDefault();
              if (!blocked && !save.isPending)
                save.mutate(op.name === undefined ? op : { ...op, data: { name: name.trim() } });
            }}
          >
            {blocked ? (
              <p>{removal}</p>
            ) : op.name !== undefined ? (
              <label>
                {l('카테고리 이름', 'Category name')}
                <input
                  autoFocus
                  required
                  value={name}
                  disabled={save.isPending}
                  onChange={(e) => {
                    setName(e.target.value);
                    save.reset();
                  }}
                />
              </label>
            ) : (
              <p>{op.detail}</p>
            )}
            {!blocked && save.isError && <p role="alert">{problem}</p>}
            <div className="drive-controls">
              <button type="button" className="drive-btn" disabled={save.isPending} onClick={close}>
                {blocked ? t('close') : t('files.cancel')}
              </button>
              {!blocked && (
                <button
                  className="drive-btn primary"
                  disabled={
                    save.isPending ||
                    (op.name !== undefined &&
                      (!name.trim() ||
                        Array.from(name.trim()).length > 50 ||
                        name.trim() === op.name))
                  }
                >
                  {op.name !== undefined ? t('files.save') : op.title}
                </button>
              )}
            </div>
          </form>
        </Modal>
      )}
    </section>
  );
}
