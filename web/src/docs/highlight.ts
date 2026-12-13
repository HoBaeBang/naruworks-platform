import hljs from 'highlight.js/lib/core';
import typescript from 'highlight.js/lib/languages/typescript';
import javascript from 'highlight.js/lib/languages/javascript';
import python from 'highlight.js/lib/languages/python';
import rust from 'highlight.js/lib/languages/rust';
import sql from 'highlight.js/lib/languages/sql';
import json from 'highlight.js/lib/languages/json';
import bash from 'highlight.js/lib/languages/bash';

for (const [name, language] of Object.entries({
  typescript,
  javascript,
  python,
  rust,
  sql,
  json,
  bash,
})) {
  hljs.registerLanguage(name, language);
}
export function highlight(text: string, language: string) {
  return hljs.highlight(text, { language, ignoreIllegals: true }).value;
}
