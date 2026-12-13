-- 소스는 기존 본문에 그대로 보존하고 코드 블록에만 표시 언어를 둔다.
ALTER TABLE docs_blocks
    DROP CONSTRAINT docs_blocks_kind_check,
    ADD CONSTRAINT docs_blocks_kind_check CHECK (kind IN (
        'paragraph','heading1','heading2','heading3','heading4','bullet','quote',
        'numbered','checklist','toggle','callout','divider','table','code','math','mermaid'
    )),
    ADD COLUMN language text,
    ADD CONSTRAINT docs_blocks_source_language CHECK (
        (kind = 'code' AND language IS NOT NULL AND language IN
          ('plaintext','typescript','javascript','python','rust','sql','json','bash'))
        OR (kind <> 'code' AND language IS NULL)
    ),
    ADD CONSTRAINT docs_blocks_source_marks CHECK (
        kind NOT IN ('code','math','mermaid') OR marks='[]'::jsonb
    );
