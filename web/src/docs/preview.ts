import mermaidUrl from 'mermaid/dist/mermaid.min.js?url';
import { label } from './selection';
import type { SourceKind } from './paragraph';

// 다이어그램은 별도 출처에서 그린다. 원문은 HTML에 삽입하지 않고 전용 포트로 전달한다.
function diagram(container: HTMLElement, text: string, onError: (line?: number) => void) {
  const frame = document.createElement('iframe');
  frame.sandbox.add('allow-scripts');
  frame.title = label('Mermaid 다이어그램', 'Mermaid diagram');
  frame.referrerPolicy = 'no-referrer';
  frame.tabIndex = -1;
  const nonce = crypto.randomUUID();
  const url = new URL(mermaidUrl, location.href).href;
  frame.srcdoc = `<!doctype html><meta charset="utf-8">
 <meta http-equiv="Content-Security-Policy" content="default-src 'none';script-src 'nonce-${nonce}';style-src 'unsafe-inline';base-uri 'none';form-action 'none'">
 <style>body{margin:0}svg{display:block;margin:auto;max-height:480px}</style>
 <script nonce="${nonce}" src="${url}"></script>
 <script nonce="${nonce}">
 window.addEventListener('message',async ({data,ports})=>{
   const port=ports[0];
   try {
     mermaid.initialize({startOnLoad:false,securityLevel:'strict',htmlLabels:false,theme:'base',flowchart:{nodeSpacing:24,rankSpacing:32,padding:10},
       themeVariables:{primaryColor:'#eaf3ff',primaryTextColor:'#1a2f50',primaryBorderColor:'#5299ed',lineColor:'#597696',fontFamily:'system-ui'}});
     const result=await mermaid.render('chart',data);
     document.body.innerHTML=result.svg;
     const report=()=>port.postMessage({height:document.body.offsetHeight});
     new ResizeObserver(report).observe(document.body);
     report();
   } catch(error) {
     port.postMessage({line:Number(error.message?.match(/line (\\d+)/i)?.[1]) || error.hash?.loc?.first_line});
   }
 },{once:true});
 </script>`;
  // DOM 이동으로 iframe이 다시 로드되면 새 포트로 렌더링한다.
  let current: MessagePort | undefined;
  let timeout: number;
  frame.onload = () => {
    clearTimeout(timeout);
    current?.close();
    const { port1, port2 } = new MessageChannel();
    current = port1;
    container.dataset.state = 'loading';
    timeout = window.setTimeout(() => {
      port1.close();
      onError();
    }, 12000);
    port1.onmessage = ({ data }) => {
      if (current !== port1) return;
      clearTimeout(timeout);
      if (typeof data.height !== 'number') {
        port1.close();
        return onError(data.line);
      }
      if (data.height > 0) {
        frame.height = String(Math.min(500, data.height + 2));
        container.dataset.state = 'ready';
      }
    };
    frame.contentWindow?.postMessage(text, '*', [port2]);
  };
  container.append(frame);
}

export async function preview(
  host: HTMLElement,
  kind: SourceKind,
  text: string,
  language?: string,
) {
  const box = document.createElement('div');
  box.className = 'source-preview';
  host.replaceChildren(box);
  function error(line?: number) {
    box.dataset.state = 'error';
    const prefix = line ? label(line + '행 · ', 'Line ' + line + ' · ') : '';
    box.textContent =
      prefix +
      label(
        '미리보기를 표시할 수 없습니다. 원문을 확인해 주세요.',
        'Preview unavailable. Check the source.',
      );
  }
  if (!text) {
    box.textContent = label(
      '원문을 입력하면 여기에 표시됩니다.',
      'Enter source to preview it here.',
    );
    box.dataset.state = 'empty';
    return;
  }
  try {
    if (kind === 'mermaid') {
      diagram(box, text, error);
      return;
    }
    if (kind === 'math') {
      const [{ default: katex }] = await Promise.all([
        import('katex'),
        import('katex/dist/katex.min.css'),
      ]);
      katex.render(text, box, {
        displayMode: true,
        throwOnError: true,
        trust: false,
        maxExpand: 300,
        maxSize: 20,
      });
    } else {
      const pre = document.createElement('pre');
      if (!language || language === 'plaintext') pre.textContent = text;
      else pre.innerHTML = (await import('./highlight')).highlight(text, language);
      box.append(pre);
    }
    box.dataset.state = 'ready';
  } catch (e) {
    if (kind === 'code') {
      const pre = document.createElement('pre');
      pre.textContent = text;
      box.replaceChildren(pre);
      box.dataset.state = 'plain';
      return;
    }
    const pos = (e as { position?: number }).position;
    error(typeof pos === 'number' ? text.slice(0, pos).split('\n').length : undefined);
  }
}
