-- 전체 페이지와 원본은 별개다. 행의 제목 값과 본문은 연결된 페이지에만 둔다.
CREATE TABLE docs_databases (
    document_id UUID NOT NULL,
    id UUID NOT NULL DEFAULT gen_random_uuid(),
    page_id UUID NOT NULL,
    PRIMARY KEY (document_id, id),
    UNIQUE (document_id, page_id),
    UNIQUE (document_id, id, page_id),
    FOREIGN KEY (document_id, page_id) REFERENCES docs_pages(document_id, id) ON DELETE CASCADE
);

CREATE TABLE docs_properties (
    document_id UUID NOT NULL,
    id UUID NOT NULL DEFAULT gen_random_uuid(),
    source_id UUID NOT NULL,
    kind TEXT NOT NULL CHECK (kind = 'title'),
    PRIMARY KEY (document_id, id),
    UNIQUE (document_id, source_id, kind),
    FOREIGN KEY (document_id, source_id) REFERENCES docs_databases(document_id, id) ON DELETE CASCADE
);

-- 같은 문서의 원본 페이지 바로 아래에만 행을 연결한다. 순서는 기존 페이지 순서를 따른다.
ALTER TABLE docs_pages ADD UNIQUE (document_id, id, parent_id);
CREATE TABLE docs_rows (
    document_id UUID NOT NULL,
    id UUID NOT NULL DEFAULT gen_random_uuid(),
    source_id UUID NOT NULL,
    source_page_id UUID NOT NULL,
    page_id UUID NOT NULL,
    PRIMARY KEY (document_id, id),
    UNIQUE (document_id, page_id),
    FOREIGN KEY (document_id, source_id, source_page_id)
        REFERENCES docs_databases(document_id, id, page_id) ON DELETE CASCADE,
    FOREIGN KEY (document_id, page_id, source_page_id)
        REFERENCES docs_pages(document_id, id, parent_id) ON DELETE CASCADE
);
CREATE INDEX docs_rows_source ON docs_rows(document_id, source_id);
