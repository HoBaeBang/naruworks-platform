import { useCallback, useEffect, useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useNavigate } from 'react-router-dom';
import { ApiError, changeSession, getSession, type Action } from './api';

const sessionKey = ['session'];
const refreshMs = 4 * 60 * 1000;

export function useSession() {
  const client = useQueryClient();
  const navigate = useNavigate();
  const [notice, setNotice] = useState<'expired' | 'blocked' | 'failed' | null>(null);
  const query = useQuery({
    queryKey: sessionKey,
    queryFn: ({ signal }) => getSession(signal),
    retry: false,
    gcTime: 0,
  });
  const session = query.isError ? null : query.data;
  const id = session?.sessionId;
  useEffect(() => {
    if (query.isSuccess && !session?.dataRestored) sessionStorage.removeItem('naru.restoreSeen');
  }, [query.isSuccess, session?.dataRestored]);
  const end = useCallback(
    (reason: 'expired' | 'blocked' | null) => {
      setNotice(reason);
      void client.cancelQueries({ queryKey: sessionKey });
      client.removeQueries({ queryKey: ['catalog'] });
      client.removeQueries({ queryKey: ['drive'] });
      client.removeQueries({ queryKey: ['account'] });
      client.setQueryData(sessionKey, null);
      if (!reason) navigate('/login', { replace: true });
    },
    [client, navigate],
  );
  const expire = useCallback(() => end('expired'), [end]);
  const { mutate, isPending } = useMutation({
    mutationFn: async (action: Action) => {
      if (!id) throw new ApiError(401, 'AUTH_REQUIRED');
      await changeSession(id, action);
    },
    onSuccess: (_, action) => {
      if (action === 'logout') return end(null);
      setNotice(null);
      return client.invalidateQueries({ queryKey: sessionKey });
    },
    onError: (err) => {
      if (err instanceof ApiError) {
        if (err.code === 'MEMBER_SUSPENDED') return end('blocked');
        if (err.status === 401) return end('expired');
        if (err.code === 'SESSION_CHANGED' || err.code === 'CSRF_REJECTED') {
          void client.invalidateQueries({ queryKey: sessionKey });
        }
      }
      setNotice('failed');
    },
  });
  useEffect(() => {
    if (!id) return;
    let last = Date.now();
    let timer: number;
    function refresh() {
      window.clearTimeout(timer);
      if (document.visibilityState !== 'visible') return;
      if (Date.now() - last >= refreshMs) {
        last = Date.now();
        mutate('refresh');
      }
      timer = window.setTimeout(refresh, Math.max(0, last + refreshMs - Date.now()));
    }
    refresh();
    document.addEventListener('visibilitychange', refresh);
    return () => {
      clearTimeout(timer);
      document.removeEventListener('visibilitychange', refresh);
    };
  }, [id, mutate]);
  return {
    query,
    session,
    notice,
    dismiss: () => setNotice(null),
    change: mutate,
    isPending,
    expire,
  };
}
