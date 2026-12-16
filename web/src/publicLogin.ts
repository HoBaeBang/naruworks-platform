import type { MouseEvent } from 'react';
import { googleStart } from './api';

const slot = 'naru.publicLogin';
const lifetime = 5 * 60_000;
export const isPublicKey = (value: unknown): value is string =>
  typeof value === 'string' && /^[A-Za-z0-9_-]{43}$/.test(value);

export const isFormKey = (value: unknown): value is string =>
  typeof value === 'string' && /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/.test(value);

export function sameTab(event: MouseEvent) {
  return event.button === 0 && !event.ctrlKey && !event.metaKey && !event.altKey && !event.shiftKey;
}

// 공유 키는 인증 시작 URL에 싣지 않는다. 탭을 떠나기 직전에만 복귀 정보와 묶는다.
export function startPublicLogin(event: MouseEvent, key: string, form = false) {
  if (!sameTab(event) || !(form ? isFormKey(key) : isPublicKey(key))) return;
  const id = crypto.randomUUID();
  try {
    sessionStorage.setItem(slot, JSON.stringify({ id, key, form, at: Date.now() }));
  } catch {
    return; // 저장이 차단되면 일반 로그인 링크를 따른다.
  }
  event.preventDefault();
  location.assign(googleStart('/?shareLogin=' + id));
}

export function readPublicLogin(search: string) {
  try {
    const data = JSON.parse(sessionStorage.getItem(slot) ?? 'null');
    if (
      typeof data?.id !== 'string' ||
      !/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/.test(data.id) ||
      search !== '?shareLogin=' + data.id ||
      !(data.form === true ? isFormKey(data.key) : isPublicKey(data.key)) ||
      !Number.isSafeInteger(data.at) ||
      data.at > Date.now() ||
      Date.now() - data.at > lifetime
    )
      return null;
    return { form: data.form === true, key: data.key as string, expires: data.at + lifetime };
  } catch {
    return null;
  }
}

// 새 문서 하나에서만 확인한다. 취소·일반 로그인·일치하지 않는 복귀에서도 폐기한다.
export function clearPublicLogin() {
  try {
    sessionStorage.removeItem(slot);
  } catch {
    // 브라우저에서 저장소를 사용할 수 없으면 복귀도 생략한다.
  }
}
