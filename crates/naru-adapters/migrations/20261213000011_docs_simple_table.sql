-- 일반 표는 본문과 서식이 없는 독립 블록이다. 기존 문단에는 셀 자료를 만들지 않는다.
ALTER TABLE docs_blocks
    DROP CONSTRAINT docs_blocks_kind_check,
    ADD CONSTRAINT docs_blocks_kind_check CHECK (kind IN (
        'paragraph','heading1','heading2','heading3','heading4','bullet','quote',
        'numbered','checklist','toggle','callout','divider','table'
    )),
    ADD COLUMN cells jsonb,
    ADD CONSTRAINT docs_blocks_table_shape CHECK (
        (kind <> 'table' AND cells IS NULL) OR
        (kind = 'table' AND body = '' AND marks = '[]'::jsonb AND cells IS NOT NULL
         AND jsonb_typeof(cells) = 'array' AND jsonb_array_length(cells) BETWEEN 1 AND 100)
    );
