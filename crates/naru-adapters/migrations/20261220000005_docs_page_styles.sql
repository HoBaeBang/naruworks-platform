-- 루트는 page_id가 NULL이다. 기본 꾸미기로 되돌리면 행을 지운다.
CREATE TABLE docs_page_styles (
    document_id UUID NOT NULL REFERENCES docs_documents(id) ON DELETE CASCADE,
    page_id UUID,
    style JSONB NOT NULL,
    UNIQUE NULLS NOT DISTINCT(document_id, page_id),
    FOREIGN KEY (document_id, page_id) REFERENCES docs_pages(document_id, id) ON DELETE CASCADE
);

-- 꾸미기만 바꾸면 위키의 본문 검증 시각은 유지한다.
DROP TRIGGER docs_wiki_change ON docs_changes;
CREATE TRIGGER docs_wiki_change AFTER INSERT ON docs_changes FOR EACH ROW
WHEN (coalesce(NEW.block_operation::jsonb->>'action','') NOT IN
    ('wiki','database','createPage','createDatabase','createRow','duplicatePage','movePage','setPageState','setPageStyle'))
EXECUTE FUNCTION docs_wiki_invalidate();
