import { useTranslation } from 'react-i18next';
import { Database, FileText, LockKeyhole, Type } from 'lucide-react';
import type { Page, PageControls } from './editor';

type Props = { documentId: string; source: Page; view: PageControls };

export function DatabaseTable({ documentId, source, view }: Props) {
  const { i18n } = useTranslation();
  const label = (ko: string, en: string) => (i18n.language === 'en' ? en : ko);
  const rows = view.pages.filter(
    (page) => page.rowId && page.sourceId === source.sourceId && page.parentId === source.id,
  );
  return (
    <table className="doc-database">
      <caption>
        <Database aria-hidden size={16} />
        {label('데이터베이스', 'Database')}
      </caption>
      <thead>
        <tr>
          <th scope="col">
            <Type aria-hidden size={16} />
            {label('제목', 'Title')}
          </th>
        </tr>
      </thead>
      <tbody>
        {!rows.length && (
          <tr>
            <td>
              <p>
                {view.canEdit
                  ? label(
                      '위의 행 추가를 눌러 첫 페이지를 만드세요.',
                      'Select Add row above to create the first page.',
                    )
                  : label('아직 행이 없습니다.', 'No rows yet.')}
              </p>
            </td>
          </tr>
        )}
        {rows.map((row) => (
          <tr key={row.rowId}>
            <td>
              <a data-page-link="" href={'/docs/' + documentId + '/pages/' + row.id}>
                <FileText size={17} aria-hidden />
                {row.title}
                {row.state === 'locked' && (
                  <LockKeyhole size={15} aria-label={label('잠김', 'Locked')} />
                )}
              </a>
            </td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}
