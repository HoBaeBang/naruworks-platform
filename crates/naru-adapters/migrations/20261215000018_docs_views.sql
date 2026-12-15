-- 기본 표는 원본 자체다. 직접 저장한 보기만 별도 ID로 관리한다.
CREATE TABLE docs_views (
    document_id UUID NOT NULL,
    source_id UUID NOT NULL,
    id UUID NOT NULL DEFAULT gen_random_uuid(),
    owner_id UUID REFERENCES members(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (kind='table'),
    name TEXT NOT NULL CHECK (char_length(btrim(name)) BETWEEN 1 AND 80 AND name !~ '[[:cntrl:]]'),
    search TEXT NOT NULL CHECK (char_length(search)<=200 AND (owner_id IS NOT NULL OR search='')),
    match_any BOOLEAN NOT NULL,
    position BIGINT GENERATED ALWAYS AS IDENTITY,
    PRIMARY KEY (document_id,source_id,id),
    FOREIGN KEY (document_id,source_id) REFERENCES docs_databases(document_id,id) ON DELETE CASCADE
);
CREATE UNIQUE INDEX docs_view_names ON docs_views(document_id,source_id,owner_id,lower(btrim(name))) NULLS NOT DISTINCT;

-- 열·선택지를 삭제하면 해당 조건만 사라진다. 개명·이동은 조건에 영향을 주지 않는다.
CREATE TABLE docs_view_rules (
    document_id UUID NOT NULL,
    source_id UUID NOT NULL,
    view_id UUID NOT NULL,
    position INTEGER NOT NULL CHECK (position BETWEEN 0 AND 15),
    property_id UUID NOT NULL,
    kind TEXT NOT NULL,
    operator TEXT NOT NULL CHECK (operator IN ('asc','desc','empty','present','contains','equals','gt','lt','has','checked','unchecked')),
    argument TEXT NOT NULL CHECK (char_length(argument)<=200),
    option_id UUID,
    CHECK ((operator='has')=(option_id IS NOT NULL)),
    PRIMARY KEY (document_id,source_id,view_id,position),
    FOREIGN KEY (document_id,source_id,view_id) REFERENCES docs_views(document_id,source_id,id) ON DELETE CASCADE,
    FOREIGN KEY (document_id,source_id,property_id,kind) REFERENCES docs_properties(document_id,source_id,id,kind) ON DELETE CASCADE,
    FOREIGN KEY (document_id,source_id,property_id,kind,option_id)
        REFERENCES docs_property_options(document_id,source_id,property_id,kind,id) ON DELETE CASCADE
);
CREATE INDEX docs_view_refs ON docs_view_rules(document_id,source_id,property_id,kind,option_id);
