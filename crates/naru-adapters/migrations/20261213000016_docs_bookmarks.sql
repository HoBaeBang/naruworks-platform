-- 북마크 제목과 주소는 기존 본문과 단일 링크 서식으로 함께 복원한다.
ALTER TABLE docs_blocks
    DROP CONSTRAINT docs_blocks_kind_check,
    ADD CONSTRAINT docs_blocks_kind_check CHECK (kind IN (
        'paragraph','heading1','heading2','heading3','heading4','bullet','quote',
        'numbered','checklist','toggle','callout','divider','table','code','math','mermaid',
        'attachment','bookmark'
    )),
    ADD CONSTRAINT docs_blocks_bookmark_shape CHECK (
        kind <> 'bookmark' OR (
            char_length(body) BETWEEN 1 AND 300 AND jsonb_array_length(marks)=1
            AND marks @> '[{"kind":"link","start":0}]'::jsonb
            AND COALESCE(marks->0->>'value','') ~ '^https?://'
        )
    );
