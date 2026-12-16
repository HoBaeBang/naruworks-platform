import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { useQuery } from '@tanstack/react-query';
import { ApiError } from '../api';
import { Feedback } from '../Common';
import { isPublicKey } from '../publicLogin';
import { Responses, type Prompts } from './MemberForm';

export default function PublicForm({ linkKey }: { linkKey: string }) {
  const { t, i18n } = useTranslation();
  const [id] = useState(() => crypto.randomUUID());
  const valid = isPublicKey(linkKey);
  async function request(signal?: AbortSignal, body?: string) {
    const response = await fetch('/api/v1/public/forms', {
      signal,
      body,
      method: body ? 'POST' : 'GET',
      credentials: 'omit',
      cache: 'no-store',
      redirect: 'error',
      referrerPolicy: 'no-referrer',
      headers: { 'X-Form-Link': linkKey, 'Content-Type': 'application/json' },
    });
    if (!response.ok) throw new ApiError(response.status, 'FORM_UNAVAILABLE');
    return response;
  }
  const query = useQuery({
    queryKey: ['public-form', id],
    enabled: valid,
    retry: false,
    gcTime: 0,
    refetchInterval: 5000,
    queryFn: async ({ signal }): Promise<Prompts & { version: string }> =>
      (await request(signal)).json(),
  });
  if (!valid || query.isError)
    return (
      <Feedback
        text={i18n.language === 'en' ? 'This form is unavailable.' : '현재 응답할 수 없는 폼입니다.'}
      />
    );
  if (!query.data) return <Feedback text={t('loading')} />;
  return (
    <Responses
      key={query.data.version}
      form={query.data}
      request={{
        version: query.data.version,
        send: async (body) => {
          await request(undefined, body);
        },
      }}
    />
  );
}
