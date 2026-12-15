import { stageNames, type ViewRule, type ViewSettings } from './commands';
import type { Page, Property } from './editor';
import { displayField, fieldError } from './propertyFields';

export function category({ kind }: Property) {
  if (['number', 'autoNumber', 'formula', 'rollup'].includes(kind)) return 'number';
  if (['date', 'dateRange', 'createdAt', 'editedAt'].includes(kind)) return 'date';
  if (['select', 'multiSelect', 'status'].includes(kind)) return 'option';
  return kind === 'checkbox' ? 'checkbox' : 'text';
}

export function operators(prop: Property) {
  const choices = {
    checkbox: ['checked', 'unchecked'], option: ['has'], text: ['contains', 'equals'],
    date: ['equals', 'gt', 'lt'], number: ['equals', 'gt', 'lt'],
  };
  return [...choices[category(prop)], 'empty', 'present'];
}

export const needsValue = (op: string) => ['equals', 'gt', 'lt', 'has', 'contains'].includes(op);

export function validRule(prop: Property, { operator, value }: ViewRule) {
  if (!needsValue(operator)) return true;
  if (operator === 'has') return prop.options?.some(o => o.id === value);
  const type = category(prop);
  if (type === 'number' || type === 'date')
    return value.length <= 128 && fieldError(type, value, ko => ko) === '';
  return Boolean(value.trim());
}

// 128자리 십진수의 부호·정수부·소수부를 손실 없이 비교한다.
function decimal(a: string, b: string) {
  const parts = (s: string) => {
    const [whole, fraction = ''] = s.replace(/^-/, '').split('.');
    const digits = whole.replace(/^0+/, '');
    return { digits, fraction: fraction.replace(/0+$/, ''), sign: s.startsWith('-') && /[1-9]/.test(s) ? -1 : 1 };
  };
  const x = parts(a), y = parts(b);
  const cmp = (l: string, r: string) => l < r ? -1 : l > r ? 1 : 0;
  return x.sign - y.sign || x.sign * (x.digits.length - y.digits.length ||
    cmp(x.digits, y.digits) || cmp(x.fraction, y.fraction));
}

export function localDay(value: string) {
  const d = new Date(value);
  return [d.getFullYear(), String(d.getMonth() + 1).padStart(2, '0'), String(d.getDate()).padStart(2, '0')].join('-');
}

export function cell(row: Page, p: Property, source: Page, related: Map<string, Page>, lang: 'en' | 'ko') {
  if (p.id === source.titlePropertyId) return row.title;
  const value = row.values?.[p.id];
  if (p.kind === 'file') return row.files?.[p.id]?.name ?? '';
  if (p.kind === 'verification') {
    const v = row.verifications?.[p.id];
    if (!v) return '';
    const status = lang === 'ko'
      ? v.cancelled ? '검증 취소됨' : v.expired ? '만료됨' : '검증 완료'
      : v.cancelled ? 'Revoked' : v.expired ? 'Expired' : 'Verified';
    return [status, v.actor, v.expiresOn].join(' ');
  }
  if (Array.isArray(value)) {
    if (p.kind === 'relation') return value.map(id => related.get(id)).filter(r => r && r.sourceId === p.targetId)
      .map(r => r!.title).join(', ');
    return p.options?.filter(o => value.includes(o.id))
      .map(o => o.stage ? o.name + ' (' + stageNames[lang][o.stage] + ')' : o.name).join(', ') ?? '';
  }
  if (typeof value === 'boolean') return lang === 'ko' ? value ? '선택됨' : '해제됨' : value ? 'Checked' : 'Unchecked';
  if (value === undefined || (category(p) === 'number' && !/^-?\d+(\.\d+)?$/.test(value))) return '';
  return displayField(p.kind, value);
}

export function matchesRule({ propertyId, operator, value }: ViewRule, row: Page,
  byId: Map<string, Property>, get: (p: Property) => string) {
  const p = byId.get(propertyId);
  if (!p || !validRule(p, { propertyId, operator, value })) return false;
  const text = get(p);
  if (operator === 'empty') return text === '';
  if (!text) return false;
  if (operator === 'present') return true;
  const raw = row.values?.[propertyId];
  if (operator === 'has') return Array.isArray(raw) && raw.includes(value);
  if (operator === 'checked' || operator === 'unchecked') return raw === (operator === 'checked');
  if (operator === 'contains') return text.toLowerCase().includes(value.toLowerCase());
  const type = category(p);
  if (type === 'text') return text.toLowerCase() === value.toLowerCase();
  const date = type === 'date' && (p.kind === 'createdAt' || p.kind === 'editedAt')
    ? localDay(text) : text.slice(0, 10);
  const diff = type === 'number' ? decimal(text, value) : date.localeCompare(value);
  return operator === 'equals' ? diff === 0 : operator === 'gt' ? diff > 0 : diff < 0;
}

export function queryRows(rows: Page[], source: Page, pages: Page[], fields: Property[], settings: ViewSettings, lang: 'en' | 'ko') {
  const search = settings.search.trim().toLowerCase();
  const { filters, sorts, matchAny } = settings;
  if (!search && !filters.length && !sorts.length) return rows;
  const byId = new Map(fields.map(p => [p.id, p]));
  const related = new Map(pages.filter(p => p.rowId).map(p => [p.rowId!, p]));
  const collator = new Intl.Collator(lang, { numeric: true, sensitivity: 'base' });
  const results = [];
  for (const row of rows) {
    const cache = new Map<string, string>();
    const get = (p: Property) => {
      if (!cache.has(p.id)) cache.set(p.id, cell(row, p, source, related, lang));
      return cache.get(p.id)!;
    };
    if (search && !fields.some(p => get(p).toLowerCase().includes(search))) continue;
    const matches = (rule: ViewRule) => matchesRule(rule, row, byId, get);
    if (filters.length && !(matchAny ? filters.some(matches) : filters.every(matches))) continue;
    results.push({ row, keys: sorts.map(rule => {
      const prop = byId.get(rule.propertyId);
      return prop ? get(prop) : '';
    }) });
  }
  return results.sort((a, b) => {
    for (const [i, rule] of sorts.entries()) {
      const x = a.keys[i], y = b.keys[i];
      if (!x && !y) continue;
      if (!x || !y) return x ? -1 : 1;
      const prop = byId.get(rule.propertyId)!;
      const diff = category(prop) === 'number' ? decimal(x, y)
        : prop.kind === 'createdAt' || prop.kind === 'editedAt' ? Date.parse(x) - Date.parse(y)
        : collator.compare(x, y);
      if (diff) return rule.operator === 'desc' ? -diff : diff;
    }
    return 0;
  }).map(item => item.row);
}
