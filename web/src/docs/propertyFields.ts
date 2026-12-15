import type { PropertyKind } from './commands';

export function calendarDate(value: string) {
  if (!/^[0-9]{4}-[0-9]{2}-[0-9]{2}$/.test(value)) return false;
  const [year, month, day] = value.split('-').map(Number);
  const leap = year % 4 === 0 && (year % 100 !== 0 || year % 400 === 0);
  const days = [31, leap ? 29 : 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
  return year > 0 && day > 0 && day <= days[month - 1];
}

function domain(host: string) {
  return host.length <= 253 && host.split('.').every(
    (part) => /^[a-zA-Z0-9-]{1,63}$/.test(part) && !part.startsWith('-') && !part.endsWith('-'),
  );
}

function webUrl(value: string) {
  const authority = /^https?:\/\/([^/?#]+)/i.exec(value)?.[1];
  if (!authority || authority.includes('@') || authority.endsWith(':') ||
      [...value].length > 2048 || /[\s\p{Cc}\\<>"]/u.test(value)) return false;
  try {
    const { hostname } = new URL(value);
    return hostname.startsWith('[') || domain(hostname);
  } catch {
    return false;
  }
}

function email(value: string) {
  const [local, host, ...extra] = value.split('@');
  return value.length <= 254 && extra.length === 0 && Boolean(host) &&
    /^[a-zA-Z0-9.!#$%&'*+/=?^_`{|}~-]{1,64}$/.test(local) &&
    !local.startsWith('.') && !local.endsWith('.') && !local.includes('..') &&
    host.includes('.') && domain(host);
}

function phone(value: string) {
  if (value.length > 40 || !/^\+?[0-9(]/.test(value) || !/[0-9]$/.test(value)) return false;
  const digits = value.replace(/[^0-9]/g, '').length;
  return digits >= 3 && digits <= 15 && /^\+?(?:[0-9 .-]|\([0-9]+\))+$/.test(value);
}

export function readLocation(kind: PropertyKind, value: string) {
  const [name, pair = ''] = kind === 'place' ? value.split('\n') : ['', value];
  const [latitude, longitude = ''] = pair.split(',');
  return { name, latitude, longitude };
}

export function writeLocation({ name, latitude, longitude }: ReturnType<typeof readLocation>, place: boolean) {
  const pair = latitude || longitude ? latitude + ',' + longitude : '';
  return place ? name + (pair ? '\n' + pair : '') : pair;
}

function within(raw: string, limit: number) {
  const match = /^-?([0-9]{1,3})(?:\.([0-9]{1,20}))?$/.exec(raw);
  if (!match) return false;
  const whole = Number(match[1]);
  return whole < limit || (whole === limit && !/[1-9]/.test(match[2] ?? ''));
}

export function fieldError(kind: PropertyKind, value: string, label: (ko: string, en: string) => string) {
  if (kind === 'location' || kind === 'place') {
    const [name, pair, ...extra] = kind === 'place' ? value.split('\n') : ['', value];
    if (kind === 'place') {
      if (!name.trim() || [...name].length > 200 || /\p{Cc}/u.test(name))
        return label('장소명을 한 줄로 200자 이내로 입력해 주세요.', 'Enter a single-line place name of up to 200 characters.');
      if (pair === undefined) return '';
    }
    const [lat, lon, ...rest] = pair.split(',');
    if (extra.length || rest.length || !lat || !lon)
      return label('위도와 경도를 함께 입력해 주세요.', 'Enter latitude and longitude together.');
    if (!within(lat, 90) || !within(lon, 180))
      return label('위도는 -90~90, 경도는 -180~180 사이로 소수점 아래 20자리까지 입력해 주세요.',
        'Use latitude −90 to 90 and longitude −180 to 180, with up to 20 decimal places.');
  }
  if (kind === 'date' && !calendarDate(value))
    return label('올바른 날짜를 입력해 주세요.', 'Enter a valid date.');
  if (kind === 'dateRange') {
    const [start, end, ...extra] = value.split('/');
    if (extra.length || !calendarDate(start) || !calendarDate(end))
      return label('시작일과 종료일을 모두 입력해 주세요.', 'Enter both dates.');
    if (start > end)
      return label('종료일은 시작일과 같거나 이후여야 합니다.', 'End date must be on or after start date.');
  }
  if (kind === 'url' && !webUrl(value))
    return label('로그인 정보가 없는 HTTP 또는 HTTPS 주소를 입력해 주세요.', 'Enter an HTTP or HTTPS URL without credentials.');
  if (kind === 'email' && !email(value))
    return label('이메일 주소 형식을 확인해 주세요.', 'Check the email address.');
  if (kind === 'phone' && !phone(value))
    return label('숫자 3~15자리와 맨 앞의 +, 공백, 괄호, 점, 하이픈만 사용할 수 있습니다.', 'Use 3–15 digits, an optional leading +, spaces, parentheses, periods or hyphens.');
  if (kind === 'number' && !/^-?[0-9]+(?:\.[0-9]+)?$/.test(value))
    return label('정수 또는 소수를 입력해 주세요.', 'Enter an integer or decimal.');
  return '';
}

export function displayField(kind: PropertyKind, value: string) {
  if (kind === 'location' || kind === 'place') {
    const { name, latitude, longitude } = readLocation(kind, value);
    return [name, latitude && latitude + ', ' + longitude].filter(Boolean).join(' · ');
  }
  return kind === 'dateRange' ? value.replace('/', ' – ') : value;
}
