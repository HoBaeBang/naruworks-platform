import { AttachmentDenied, attachmentView, fetchAttachment } from './attachments';
import { descriptionTools } from './images';
import type { Paragraph } from './paragraph';
import { button, label } from './selection';

export type Media = { mime: string; description: string };

export function mediaView(
  p: Paragraph,
  path: string,
  signal: AbortSignal,
  editable: boolean,
  open: (p: Paragraph) => void,
) {
  const file = p.attachment!;
  const media = p.media!;
  const video = media.mime.startsWith('video/');
  const figure = document.createElement('figure');
  figure.className = 'doc-media';
  const header = document.createElement('div');
  header.className = 'media-header';
  const kind = document.createElement('strong');
  kind.textContent = video ? label('동영상', 'Video') : label('오디오', 'Audio');
  const name = document.createElement('bdi');
  name.textContent = file.name;
  const play = label('재생', 'Play');
  const action = button(play, file.name + ' ' + play);
  action.className = 'media-play';
  header.append(kind, name, action);
  const player = video ? document.createElement('video') : document.createElement('audio');
  if (player instanceof HTMLVideoElement) player.playsInline = true;
  player.controls = true;
  player.hidden = true;
  player.setAttribute('aria-label', file.name);
  const caption = document.createElement('figcaption');
  caption.id = 'media-' + p.id;
  caption.textContent = media.description;
  player.setAttribute('aria-describedby', caption.id);
  const status = document.createElement('p');
  status.setAttribute('role', 'status');
  const download = attachmentView(file, path, signal, true, denied);
  const tools = descriptionTools(p, download, editable, open);
  figure.append(header, player, status, tools, caption);

  let request: AbortController | undefined;
  let url: string | undefined;
  function changeAction(text: string) {
    action.textContent = text;
    action.title = file.name + ' ' + text;
    action.setAttribute('aria-label', action.title);
  }
  function stop() {
    request?.abort();
    request = undefined;
    player.onerror = null;
    player.hidden = true;
    if (url) {
      player.pause();
      player.removeAttribute('src');
      player.load();
      URL.revokeObjectURL(url);
      url = undefined;
    }
    status.textContent = '';
    changeAction(play);
  }
  function denied() {
    stop();
    action.hidden = tools.hidden = true;
    status.textContent = label(
      '파일에 접근할 수 없습니다. 공유 권한을 확인해 주세요.',
      'File unavailable. Check your access.',
    );
  }
  function failed() {
    stop();
    changeAction(label('다시 시도', 'Retry'));
    status.textContent = label(
      '재생할 수 없습니다. 연결 상태나 브라우저가 지원하는 형식을 확인해 주세요.',
      'Cannot play this file. Check your connection or browser format support.',
    );
  }
  signal.addEventListener('abort', stop, { once: true });
  action.onclick = async () => {
    if (request) return stop();
    request = new AbortController();
    const current = request.signal;
    changeAction(label('취소', 'Cancel'));
    status.textContent = label('불러오는 중…', 'Loading…');
    try {
      const blob = await fetchAttachment(file, path, current);
      if (current.aborted) return;
      if (!figure.isConnected || p.row.hidden) return stop();
      // 원본 응답은 다운로드 전용이다. 서버가 판별한 형식은 재생 요소에만 사용한다.
      url = URL.createObjectURL(blob.slice(0, blob.size, media.mime));
      player.onerror = failed;
      player.src = url;
      player.hidden = false;
      changeAction(label('정지', 'Stop'));
      status.textContent = '';
      await player.play();
    } catch (error) {
      if (current.aborted) return;
      if (error instanceof AttachmentDenied) return denied();
      // 브라우저가 추가 조작을 요구하거나 사용자가 곧바로 일시 정지한 경우.
      if (
        url &&
        error instanceof DOMException &&
        ['NotAllowedError', 'AbortError'].includes(error.name)
      )
        return;
      failed();
    }
  };
  return figure;
}
