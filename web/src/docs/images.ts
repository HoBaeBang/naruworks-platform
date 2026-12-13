import type { Paragraph } from './paragraph';
import type { Operation } from './commands';
import { button, label } from './selection';

export type ImageDescription = { alt: string; caption: string };

function element<K extends keyof HTMLElementTagNameMap>(tag: K, text = '') {
  const el = document.createElement(tag);
  el.textContent = text;
  return el;
}

const editLabel = (p: Paragraph) =>
  p.media
    ? label('미디어 설명 편집', 'Edit media description')
    : label('이미지 설명 편집', 'Edit image description');

export function imageView(
  p: Paragraph,
  path: string,
  download: HTMLButtonElement,
  editable: boolean,
  open: (p: Paragraph) => void,
) {
  const file = p.attachment!;
  const figure = element('figure');
  figure.className = 'doc-image';
  const image = element('img');
  image.loading = 'lazy';
  image.decoding = 'async';
  image.draggable = false;
  image.alt = p.image!.alt;
  // 원본 다운로드는 사용자가 명시적으로 선택할 때만 실행한다.
  const error = element(
    'p',
    label(
      '이미지를 표시할 수 없습니다. 파일 또는 권한을 확인해 주세요.',
      'Cannot display the image. Check the file or your access.',
    ),
  );
  error.hidden = true;
  error.setAttribute('role', 'status');
  image.onerror = () => {
    image.hidden = true;
    error.hidden = false;
  };
  image.src = '/api/v1' + path + '/attachments/' + encodeURIComponent(file.id) + '/preview';
  const caption = element('figcaption', p.image!.caption);
  figure.append(image, error, caption, descriptionTools(p, download, editable, open));
  return figure;
}

export function descriptionTools(
  p: Paragraph,
  download: HTMLButtonElement,
  editable: boolean,
  open: (p: Paragraph) => void,
) {
  const tools = element('div');
  tools.className = 'image-tools';
  if (p.image) tools.append(element('bdi', p.attachment!.name));
  if (editable) {
    const edit = button(label('설명 편집', 'Edit description'), editLabel(p));
    edit.onclick = () => open(p);
    tools.append(edit);
  }
  tools.append(download);
  return tools;
}

export function bindDescriptions(
  issue: (p: Paragraph, op: Operation) => boolean | undefined,
  locked: () => boolean,
  signal: AbortSignal,
) {
  let active: { close: () => void; dirty: () => boolean; reject: () => void } | undefined;
  function close() {
    active?.close();
    active = undefined;
  }
  signal.addEventListener('abort', close, { once: true });
  function open(p: Paragraph) {
    if (active || locked() || (!p.image && !p.media) || !p.view.editable || !p.row.isConnected)
      return;
    const original = p.image;
    const media = p.media;
    const fileId = p.attachment?.id;
    const dialog = element('dialog');
    dialog.className = 'table-editor image-editor';
    dialog.setAttribute('aria-label', editLabel(p));
    const heading = element('div');
    heading.className = 'table-heading';
    heading.append(element('h2', editLabel(p)));
    dialog.append(heading);
    function field(title: string, value: string, maxLength: number, hint: string) {
      const wrapper = element('label', title);
      const input = element('input');
      input.maxLength = maxLength;
      input.value = value;
      input.placeholder = hint;
      wrapper.append(input);
      dialog.append(wrapper);
      return input;
    }
    const caption = media
      ? field(
          label('대체 설명', 'Alternative description'),
          media.description,
          1000,
          label('영상이나 소리의 주요 내용을 설명해 주세요', 'Describe the video or audio'),
        )
      : field(
          label('캡션', 'Caption'),
          original!.caption,
          1000,
          label('이미지 아래에 표시할 문구', 'Text below the image'),
        );
    const alt =
      original &&
      field(
        label('대체 텍스트', 'Alternative text'),
        original.alt,
        500,
        label('이미지에서 중요한 내용을 설명해 주세요', 'Describe what matters in this image'),
      );
    if (original)
      dialog.append(
        element(
          'p',
          label(
            '화면 읽기 프로그램이 대체 텍스트를 읽습니다. 장식용 이미지라면 비워 두세요.',
            'Screen readers use the alternative text. Leave it blank for decorative images.',
          ),
        ),
      );
    const status = element('p');
    status.setAttribute('role', 'alert');
    const actions = element('div');
    actions.className = 'table-actions';
    const cancel = button(label('취소', 'Cancel'), label('취소', 'Cancel'));
    const save = button(
      label('저장', 'Save'),
      media
        ? label('미디어 설명 저장', 'Save media description')
        : label('이미지 설명 저장', 'Save image description'),
    );
    actions.append(cancel, save);
    dialog.append(status, actions);
    const dirty = () =>
      alt?.value !== original?.alt || caption.value !== (media?.description ?? original?.caption);
    const wait = (busy: boolean) => {
      save.disabled = cancel.disabled = caption.disabled = busy;
      if (alt) alt.disabled = busy;
    };
    function reject() {
      wait(false);
      status.textContent = label(
        '저장하지 못했습니다. 입력한 내용을 복사한 뒤 최신 블록을 확인해 주세요.',
        'Could not save. Copy your changes and check the latest block.',
      );
    }
    dialog.oncancel = (e) => {
      e.preventDefault();
      if (!cancel.disabled) close();
    };
    cancel.onclick = close;
    save.onclick = () => {
      if (!dirty()) return close();
      if (
        !p.row.isConnected ||
        p.attachment?.id !== fileId ||
        media?.description !== p.media?.description ||
        original?.alt !== p.image?.alt ||
        original?.caption !== p.image?.caption ||
        locked()
      )
        return reject();
      const op: Operation = alt
        ? { action: 'setImage', alt: alt.value, caption: caption.value }
        : { action: 'setMediaDescription', description: caption.value };
      if (!issue(p, op)) return reject();
      wait(true);
    };
    active = {
      close: () => {
        dialog.close();
        dialog.remove();
      },
      dirty,
      reject,
    };
    document.body.append(dialog);
    dialog.showModal();
  }
  return { open, close, dirty: () => Boolean(active?.dirty()), reject: () => active?.reject() };
}
