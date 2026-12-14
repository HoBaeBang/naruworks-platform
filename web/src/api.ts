export type Language = 'ko' | 'en';
export type Theme = 'system' | 'light' | 'dark';
export interface Session {
  sessionId: string;
  effectiveName: string;
  language: Language | null;
  theme: Theme;
  isAdmin: boolean;
  dataRestored: boolean;
}
export type Category = { id: string; name: string; sortOrder: number };
export type Service = { id: string; slug: string; categoryId: string; name: string };
export type LegalKind = 'terms' | 'privacy' | 'licenses';
export type LegalDocument = { title: string; bodyMarkdown: string };

export class ApiError extends Error {
  constructor(
    readonly status: number,
    readonly code: string,
  ) {
    super(code);
  }
}

async function request(path: string, init: RequestInit = {}) {
  const response = await fetch('/api/v1' + path, {
    credentials: 'same-origin',
    cache: 'no-store',
    ...init,
  });
  if (!response.ok) {
    const error = await response.json().catch(() => null);
    throw new ApiError(response.status, error?.code ?? 'UNAVAILABLE');
  }
  return response;
}

export async function get<T>(path: string, signal: AbortSignal): Promise<T> {
  return (await request(path, { signal })).json();
}

export function legal(kind: LegalKind, lang: string, signal: AbortSignal) {
  return get<LegalDocument>(`/legal/${kind}?lang=${encodeURIComponent(lang)}`, signal);
}

export async function catalog(signal: AbortSignal) {
  const [categories, services] = await Promise.all([
    get<{ items: Category[] }>('/catalog/categories', signal),
    get<{ items: Service[] }>('/catalog/services', signal),
  ]);
  return {
    categories: categories.items.sort((a, b) => a.sortOrder - b.sortOrder),
    services: services.items,
  };
}

export function googleStart(path: string) {
  const dest =
    !path.includes('#') && path.startsWith('/') && !path.startsWith('//') && !path.includes('\\')
      ? path
      : '/';
  return '/api/v1/auth/google/start?' + new URLSearchParams({ returnTo: dest });
}

// 다른 탭에서 쿠키를 회전할 수 있으므로 변경 직전에 같은 세션인지 확인한다.
async function read(signal?: AbortSignal) {
  const res = await request('/auth/session', { signal });
  const { sessionId, effectiveName, language, theme, isAdmin, dataRestored }: Session =
    await res.json();
  if (!sessionId || typeof effectiveName !== 'string') throw new ApiError(500, 'INVALID_SESSION');
  return {
    session: { sessionId, effectiveName, language, theme, isAdmin, dataRestored },
    csrf: res.headers.get('X-CSRF-Token'),
  };
}

export async function getSession(signal: AbortSignal) {
  try {
    return (await read(signal)).session;
  } catch (e) {
    if (e instanceof ApiError && e.status === 401 && e.code === 'AUTH_REQUIRED') return null;
    throw e;
  }
}

export type Action = 'refresh' | 'logout' | { language: Language } | { theme: Theme };
async function withSession<T>(
  sessionId: string,
  send: (headers: Record<string, string>) => Promise<T>,
) {
  async function run() {
    const { session, csrf } = await read();
    if (session.sessionId !== sessionId) throw new ApiError(409, 'SESSION_CHANGED');
    if (!csrf) throw new ApiError(403, 'CSRF_REJECTED');
    return send({ 'X-CSRF-Token': csrf });
  }
  return navigator.locks ? navigator.locks.request('naru-session', run) : run();
}

export function changeSession(sessionId: string, action: Action) {
  return withSession(sessionId, async (headers) => {
    if (typeof action === 'object') {
      await request('/account/profile', {
        method: 'PATCH',
        headers: { ...headers, 'Content-Type': 'application/json' },
        body: JSON.stringify(action),
      });
    } else {
      await request(action === 'refresh' ? '/auth/session/refresh' : '/auth/logout', {
        method: 'POST',
        headers,
      });
    }
  });
}

export function saveFolder(
  sessionId: string,
  id: string | undefined,
  change: { name?: string; parentId?: string | null },
) {
  return withSession(sessionId, async (headers) => {
    await request('/drive/folders' + (id ? '/' + encodeURIComponent(id) : ''), {
      method: id ? 'PATCH' : 'POST',
      headers: { ...headers, 'Content-Type': 'application/json' },
      body: JSON.stringify(change),
    });
  });
}

export function change(sessionId: string, path: string, init: RequestInit) {
  return withSession(sessionId, (headers) => {
    const merged = new Headers(init.headers);
    merged.set('X-CSRF-Token', headers['X-CSRF-Token']);
    return request(path, { ...init, headers: merged });
  });
}
