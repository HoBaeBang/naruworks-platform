-- 기존 문단은 그대로 유지하고 완료 상태는 체크리스트에서만 허용한다.
ALTER TABLE docs_blocks
    DROP CONSTRAINT docs_blocks_kind_check,
    ADD CONSTRAINT docs_blocks_kind_check CHECK (kind IN (
        'paragraph','heading1','heading2','heading3','heading4','bullet','quote',
        'numbered','checklist','toggle','callout','divider'
    )),
    ADD COLUMN checked BOOLEAN NOT NULL DEFAULT false,
    ADD CONSTRAINT docs_blocks_checked_kind CHECK (NOT checked OR kind='checklist'),
    ADD CONSTRAINT docs_blocks_empty_divider CHECK (kind<>'divider' OR body='');
