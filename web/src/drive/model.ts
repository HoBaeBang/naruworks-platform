import { useEffect } from 'react';
import { useInfiniteQuery, useQueryClient } from '@tanstack/react-query';
import { ApiError, get } from '../api';

export type Scope = { sessionId: string; expire: () => void };
export type DriveScope = Scope & { docsVisible: boolean };
export type Crumb = { id: string; name: string };
export type Item = Crumb & {
  documentId?: string | null;
  parentId: string | null;
  kind: 'folder' | 'file';
  sizeBytes: number | null;
  mimeType: string | null;
  isLitpageDoc: boolean;
  thumbnailStatus?: 'pending' | 'ready' | 'unsupported' | 'failed' | null;
  updatedAt: string;
  shared: boolean;
};
type FolderPage = { items: Item[]; breadcrumbs: Crumb[]; nextCursor: string | null };

export function useDriveError(error: Error | null, expire: Scope['expire']) {
  const client = useQueryClient();
  useEffect(() => {
    if (!(error instanceof ApiError)) return;
    if (error.status === 401 || error.code === 'SESSION_CHANGED') expire();
    else if (error.code === 'MEMBER_SUSPENDED' || error.code === 'CSRF_REJECTED')
      void client.invalidateQueries({ queryKey: ['session'] });
  }, [error, expire, client]);
}

export function useFolder(scope: Scope, parentId: string | null) {
  const query = useInfiniteQuery({
    queryKey: ['drive', scope.sessionId, 'items', parentId],
    initialPageParam: null as string | null,
    queryFn: ({ pageParam, signal }) => {
      const params = new URLSearchParams();
      if (parentId) params.set('parentId', parentId);
      if (pageParam) params.set('cursor', pageParam);
      return get<FolderPage>('/drive/items?' + params, signal);
    },
    getNextPageParam: (page) => page.nextCursor,
    gcTime: 0,
    retry: false,
  });
  useDriveError(query.error, scope.expire);
  const pages = query.data?.pages ?? [];
  return { query, crumbs: pages[0]?.breadcrumbs ?? [], items: pages.flatMap((page) => page.items) };
}

export function size(bytes: number | null, language: string) {
  if (bytes === null) return '—';
  const unit = Math.min(3, Math.floor(Math.log(Math.max(1, bytes)) / Math.log(1024)));
  return (
    new Intl.NumberFormat(language, { maximumFractionDigits: 1 }).format(bytes / 1024 ** unit) +
    ' ' +
    ['B', 'KB', 'MB', 'GB'][unit]
  );
}
export function kind(item: Pick<Item, 'documentId' | 'isLitpageDoc' | 'name' | 'mimeType'>) {
  if (item.documentId) return 'Naru Docs';
  if (item.isLitpageDoc) return 'Litpage';
  const ext = /\.([a-z\d]{1,8})$/i.exec(item.name);
  return ext?.[1].toUpperCase() ?? item.mimeType;
}
