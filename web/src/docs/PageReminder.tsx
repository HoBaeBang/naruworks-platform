import { useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { AlarmClock } from 'lucide-react';
import { ApiError, change, get } from '../api';

type Reminder = {
  sessionId: string;
  version: string;
  at: string | null;
  timeZone: string | null;
  due: boolean;
  read: boolean;
};
type Draft = { version: string; local: string; timeZone: string };

function localTime(at: string, timeZone: string) {
  return new Intl.DateTimeFormat('sv-SE', {
    timeZone,
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
    hourCycle: 'h23',
  }).format(new Date(at));
}

export function PageReminder({
  documentId,
  pageId,
  sessionId,
  ready,
}: {
  documentId: string;
  pageId?: string;
  sessionId: string;
  ready: boolean;
}) {
  const en = useTranslation().i18n.language === 'en';
  const label = (ko: string, english: string) => (en ? english : ko);
  const [draft, edit] = useState<Draft>();
  const path = '/docs/documents/' + documentId + '/reminder' + (pageId ? '?pageId=' + pageId : '');
  const cache = useQueryClient();
  const queryKey = ['docs-reminder', sessionId, path];
  const query = useQuery({
    queryKey,
    gcTime: 0,
    retry: false,
    refetchInterval: 2000,
    queryFn: async ({ signal }) => {
      const data = await get<Reminder>(path, AbortSignal.any([signal, AbortSignal.timeout(7000)]));
      if (data.sessionId !== sessionId) throw new Error('SESSION_CHANGED');
      return data;
    },
  });
  const update = useMutation({
    gcTime: 0,
    retry: false,
    mutationFn: async (
      command: (Draft & { action: 'set' }) | { action: 'cancel'; version: string },
    ) => {
      const response = await change(sessionId, path, {
        method: 'PUT',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(command),
        signal: AbortSignal.timeout(7000),
      });
      if ((await response.json()).sessionId !== sessionId) throw new Error('SESSION_CHANGED');
    },
    onSuccess: () => edit(undefined),
    onSettled: () =>
      Promise.all([
        cache.invalidateQueries({ queryKey }),
        cache.invalidateQueries({ queryKey: ['docs-notifications', documentId, sessionId] }),
      ]),
  });
  const data = query.isError ? undefined : query.data;
  if (!data)
    return query.isError ? (
      <p role="alert">{label('리마인더를 확인할 수 없습니다.', 'Reminder unavailable.')}</p>
    ) : null;
  const zone = data.timeZone ?? Intl.DateTimeFormat().resolvedOptions().timeZone;
  const local = data.at ? localTime(data.at, zone) : '';
  const changed = draft && data.version !== draft.version;
  const busy = update.isPending || !ready;
  return (
    <section className="page-reminder">
      <strong>
        <AlarmClock size={17} aria-hidden />{' '}
        {label('이 페이지의 내 리마인더', 'My reminder for this page')}
      </strong>
      {data.at && (
        <p role="status">
          {data.due
            ? data.read
              ? label('읽음', 'Read')
              : label('도래', 'Due')
            : label('예정', 'Scheduled')}
          {' · '}
          <time dateTime={data.at}>
            {local} · {zone}
          </time>
        </p>
      )}
      {draft ? (
        <form
          onSubmit={(event) => {
            event.preventDefault();
            if (!busy && !changed && draft.local) update.mutate({ action: 'set', ...draft });
          }}
        >
          <label>
            {label('날짜와 시각', 'Date and time')}
            <input
              type="datetime-local"
              required
              autoFocus
              value={draft.local}
              disabled={busy}
              onChange={(e) => edit({ ...draft, local: e.target.value })}
            />
          </label>
          <label>
            {label('시간대', 'Time zone')}
            <select
              value={draft.timeZone}
              disabled={busy}
              onChange={(e) => edit({ ...draft, timeZone: e.target.value })}
            >
              {[...new Set([zone, 'UTC', ...(Intl.supportedValuesOf?.('timeZone') ?? [])])].map(
                (z) => (
                  <option key={z}>{z}</option>
                ),
              )}
            </select>
          </label>
          <small>
            {label(
              '한 번만 내 알림함에 표시됩니다. 다른 기기에서도 같은 시간대를 사용합니다.',
              'Appears once in your inbox. All devices use this time zone.',
            )}
          </small>
          {changed && (
            <p role="alert">
              {label(
                '다른 기기에서 변경했습니다. 닫고 다시 설정하세요.',
                'Changed on another device. Close and reopen to edit.',
              )}
            </p>
          )}
          <div className="drive-controls">
            <button className="drive-btn" type="submit" disabled={busy || changed || !draft.local}>
              {label('저장', 'Save')}
            </button>
            <button
              className="drive-btn"
              type="button"
              disabled={update.isPending}
              onClick={() => {
                edit(undefined);
                update.reset();
              }}
            >
              {label('닫기', 'Close editor')}
            </button>
          </div>
        </form>
      ) : (
        <div className="drive-controls">
          <button
            className="drive-btn"
            type="button"
            disabled={busy}
            onClick={() => {
              update.reset();
              edit({ version: data.version, local: local.replace(' ', 'T'), timeZone: zone });
            }}
          >
            {data.at ? label('시간 변경', 'Change time') : label('리마인더 설정', 'Set reminder')}
          </button>
          {data.at && (
            <button
              className="drive-btn"
              type="button"
              disabled={busy}
              onClick={() => update.mutate({ action: 'cancel', version: data.version })}
            >
              {label('리마인더 취소', 'Cancel reminder')}
            </button>
          )}
        </div>
      )}
      {update.isError && !changed && (
        <p role="alert">
          {update.error instanceof ApiError && update.error.code === 'INVALID_REMINDER'
            ? label(
                '미래 시각을 선택하세요. 시간대에서 건너뛰거나 두 번 나타나는 시각은 사용할 수 없습니다.',
                'Choose a future time. Skipped or repeated local times are unavailable.',
              )
            : label(
                '현재 설정과 권한을 확인하세요.',
                'Check the current reminder and your access.',
              )}
        </p>
      )}
    </section>
  );
}
