// 서비스 설치 없이 저장소의 공유 소스를 읽는다. 실시간 서버는 내보내기와 무관하며 시작 시 실패시킨다.
import { registerHooks } from 'node:module';

const source = new URL('../../../../services/litpage/', import.meta.url);
const shared = new URL('packages/shared/src/', source);
const prefix = '@nc/shared/';
const guard = 'data:text/javascript,' + encodeURIComponent(
  'export class WebSocketServer { constructor() { throw new Error("외부 통신 금지"); } }',
);

export const hooks = registerHooks({
  resolve(specifier, context, next) {
    if (context.parentURL?.startsWith(source.href)) {
      if (specifier.startsWith(prefix)) return next(new URL(specifier.slice(prefix.length), shared).href, context);
      if (specifier === 'ws') return next(guard, context);
    }
    return next(specifier, context);
  },
});
