import { type Ref, useLayoutEffect, useImperativeHandle, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { useQuery } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { ArrowUpRight, Bell, Check } from 'lucide-react';
import { Modal } from '../Common';
import { change, get } from '../api';
import type { PageControls } from './editor';
import { PageReminder } from './PageReminder';
import './notifications.css';

type Item = {
  id: string;
  pageId: string | null;
  commentId?: string;
  timeZone?: string;
  kind:
    | 'reminder'
    | 'editorMention'
    | 'mention'
    | 'comment'
    | 'reply'
    | 'rowAdded'
    | 'valueChanged'
    | 'dateReached';
  at: string;
  read: boolean;
};
type Inbox = { items: Item[]; more: boolean; unread: number; sessionId: string };

export function Notifications({
  shortcut,
  visible,
  documentId,
  pageId,
  view,
  ready,
  rootTitle,
}: {
  shortcut: Ref<() => void>;
  visible: boolean;
  documentId: string;
  pageId?: string;
  rootTitle: string;
  view: PageControls;
  ready: boolean;
}) {
  const { i18n } = useTranslation();
  const label = (ko: string, en: string) => (i18n.language === 'en' ? en : ko);
  const [open, show] = useState(false);
  const [offset, move] = useState(0);
  const [saving, pending] = useState(false);
  const [error, fail] = useState(false);
  const request = useRef<AbortController | null>(null);
  useLayoutEffect(() => {
    show(false);
    pending(false);
    move(0);
    return () => request.current?.abort();
  }, [pageId]);
  function openInbox() {
    move(0);
    fail(false);
    show(true);
  }
  useImperativeHandle(shortcut, () => openInbox, []);
  const path = '/docs/documents/' + documentId + '/notifications';
  const title = label('알림함', 'Notifications');
  const query = useQuery({
    enabled: visible || open,
    queryKey: ['docs-notifications', documentId, view.sessionId, view.headSeq, offset, open],
    queryFn: async ({ signal }) => {
      const result = await get<Inbox>(
        path + '?offset=' + offset,
        AbortSignal.any([signal, AbortSignal.timeout(7000)]),
      );
      if (result.sessionId !== view.sessionId) throw new Error('SESSION_CHANGED');
      return result;
    },
    gcTime: 0,
    retry: false,
    refetchInterval: open ? 2000 : 10000,
  });
  const data = query.isError ? undefined : query.data;
  const events = {
    reminder: label('페이지 리마인더', 'Page reminder'),
    editorMention: label('공유 편집자 멘션', 'Shared editors mentioned'),
    mention: label('나를 멘션', 'Mentioned you'),
    comment: label('새 댓글', 'New comment'),
    reply: label('새 답글', 'New reply'),
    rowAdded: label('행 추가', 'Row added'),
    valueChanged: label('속성 변경', 'Property changed'),
    dateReached: label('날짜 도래', 'Date reached'),
  };
  async function read(item: Item, visit: boolean) {
    if (saving || !ready) return;
    const controller = new AbortController();
    request.current = controller;
    pending(true);
    fail(false);
    try {
      const res = await change(view.sessionId, path + '/' + item.id + '/read', {
        method: 'PUT',
        signal: controller.signal,
      });
      const { pageId, commentId } = await res.json();
      if (pageId !== item.pageId || commentId !== item.commentId) throw new Error('PAGE_CHANGED');
      if (visit && !controller.signal.aborted) {
        // 늦은 읽음 응답으로 해제된 구독이나 취소된 리마인더의 대상에 이동하지 않는다.
        if (commentId || item.kind === 'reminder') {
          const latest = await query.refetch();
          if (controller.signal.aborted) return;
          if (
            latest.isError ||
            !latest.data?.items.some(
              (n) => n.id === item.id && n.commentId === commentId && n.pageId === pageId,
            )
          )
            throw new Error('NOTICE_CHANGED');
        }
        // 문서 내 링크의 미저장 이동 방지를 그대로 거친다.
        const link = document.createElement('a');
        link.dataset.pageLink = '';
        link.href =
          '/docs/' +
          documentId +
          (pageId ? '/pages/' + pageId : '') +
          (commentId ? '#comment-' + commentId : '');
        link.hidden = true;
        document.body.append(link);
        link.click();
        link.remove();
        show(false);
      }
    } catch {
      if (!controller.signal.aborted) fail(true);
    } finally {
      if (!controller.signal.aborted) {
        await query.refetch();
        pending(false);
      }
    }
  }
  return (
    <>
      <button
        className="doc-my-tasks"
        aria-label={title}
        onClick={openInbox}
      >
        <Bell size={17} aria-hidden />
        {title}
        <b aria-live="polite">{data?.unread}</b>
      </button>
      {open &&
        createPortal(
          <Modal
            title={title}
            close={() => {
              request.current?.abort();
              pending(false);
              show(false);
              move(0);
            }}
          >
            <div className="page-form doc-inbox">
              {data && (
                <p role="status">
                  {label('이 문서의 미확인 알림', 'Unread in this document')} · {data.unread}
                </p>
              )}
              {(error || query.isError) && (
                <p role="alert">
                  {label(
                    '알림을 확인할 수 없습니다. 연결과 권한을 확인하세요.',
                    'Notifications unavailable. Check your connection and permissions.',
                  )}
                </p>
              )}
              {query.isPending && <p role="status">{label('확인 중…', 'Loading…')}</p>}
              {data && !data.items.length && (
                <p>{label('표시할 알림이 없습니다.', 'No notifications to show.')}</p>
              )}
              {data && (
                <PageReminder
                  key={pageId ?? documentId}
                  documentId={documentId}
                  pageId={pageId}
                  sessionId={view.sessionId}
                  ready={ready}
                />
              )}
              <ul>
                {data?.items.map((item) => {
                  const page = view.pages.find((p) => p.id === item.pageId);
                  const source = view.pages.find((p) => p.id === page?.parentId);
                  return (
                    <li key={item.id}>
                      <small>
                        {item.read ? (
                          label('읽음', 'Read')
                        ) : (
                          <strong>{label('미확인', 'Unread')}</strong>
                        )}
                        {' · '}
                        {events[item.kind]} ·{' '}
                        {new Date(item.at).toLocaleString(i18n.language, {
                          dateStyle: 'medium',
                          timeStyle: 'short',
                          timeZone: item.timeZone,
                        })}
                        {item.timeZone && ' · ' + item.timeZone}
                      </small>
                      <span>
                        {source && source.title + ' / '}
                        {item.pageId === null
                          ? rootTitle
                          : (page?.title ?? label('연결된 페이지', 'Linked page'))}
                      </span>
                      <div className="drive-controls">
                        {!item.read && (
                          <button
                            className="drive-btn"
                            disabled={!ready || saving}
                            onClick={() => read(item, false)}
                          >
                            <Check size={15} aria-hidden />
                            {label('읽음 표시', 'Mark as read')}
                          </button>
                        )}
                        <button
                          className="drive-btn"
                          disabled={!ready || saving}
                          onClick={() => read(item, true)}
                        >
                          {item.commentId
                            ? label('댓글 열기', 'Open comment')
                            : item.kind === 'reminder'
                              ? label('페이지 열기', 'Open page')
                              : label('행 열기', 'Open row')}
                          <ArrowUpRight size={15} aria-hidden />
                        </button>
                      </div>
                    </li>
                  );
                })}
              </ul>
              <div className="drive-controls">
                {offset > 0 && (
                  <button className="drive-btn" disabled={saving} onClick={() => move(offset - 50)}>
                    {label('이전', 'Previous')}
                  </button>
                )}
                {data?.more && (
                  <button className="drive-btn" disabled={saving} onClick={() => move(offset + 50)}>
                    {label('다음', 'Next')}
                  </button>
                )}
              </div>
            </div>
          </Modal>,
          document.body,
        )}
    </>
  );
}
