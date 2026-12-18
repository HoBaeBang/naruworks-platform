import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { Bell, BellRing } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { change, get } from '../api';

type Subscription = { sessionId: string; version: string | null; enabled: boolean };

export function PageSubscription({
  documentId,
  pageId,
  sessionId,
}: {
  documentId: string;
  pageId?: string;
  sessionId: string;
}) {
  const en = useTranslation().i18n.language === 'en';
  const path =
    '/docs/documents/' + documentId + '/subscription' + (pageId ? '?pageId=' + pageId : '');
  const queryKey = ['docs-subscription', sessionId, path];
  const cache = useQueryClient();
  const state = useQuery({
    queryKey,
    gcTime: 0,
    retry: false,
    refetchInterval: 2000,
    queryFn: async ({ signal }) => {
      const data = await get<Subscription>(
        path,
        AbortSignal.any([signal, AbortSignal.timeout(7000)]),
      );
      if (data.sessionId !== sessionId) throw new Error('SESSION_CHANGED');
      return data;
    },
  });
  const update = useMutation({
    gcTime: 0,
    retry: false,
    mutationFn: async ({ enabled, version }: Subscription) => {
      await change(sessionId, path, {
        method: 'PUT',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ enabled: !enabled, version }),
      });
    },
    onSettled: () =>
      Promise.all([
        cache.invalidateQueries({ queryKey }),
        cache.invalidateQueries({ queryKey: ['docs-notifications', documentId, sessionId] }),
      ]),
  });
  const current = state.isError ? undefined : state.data;
  return (
    <div className="thread-subscription">
      {current && (
        <button
          type="button"
          aria-pressed={current.enabled}
          disabled={update.isPending}
          onClick={() => update.mutate(current)}
        >
          {current.enabled ? <BellRing size={16} aria-hidden /> : <Bell size={16} aria-hidden />}
          {current.enabled
            ? en
              ? 'Unsubscribe from page'
              : '페이지 구독 해제'
            : en
              ? 'Subscribe to page'
              : '페이지 구독'}
        </button>
      )}
      <small>
        {current?.enabled
          ? en
            ? 'Unsubscribing clears page notifications. Mentions stay in your inbox.'
            : '해제하면 이 페이지의 구독 알림이 사라집니다. 멘션은 유지됩니다.'
          : en
            ? 'Get notifications for new comments and replies from others on this page.'
            : '이 페이지에 다른 사람이 쓴 새 댓글과 답글을 알림함에서 받습니다.'}
      </small>
      {(update.isError || state.isError) && (
        <p role="alert">
          {en
            ? 'Check your access and the current subscription.'
            : '권한과 현재 구독 상태를 확인하세요.'}
        </p>
      )}
    </div>
  );
}
