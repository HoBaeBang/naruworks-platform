-- 앞선 마이그레이션이 허용한 종류는 그대로 두고 목차를 추가한다.
DO $$
DECLARE
    allowed text;
BEGIN
    SELECT pg_get_expr(conbin, conrelid) INTO STRICT allowed
      FROM pg_constraint
     WHERE conrelid = 'docs_blocks'::regclass AND conname = 'docs_blocks_kind_check';
    EXECUTE format(
        'ALTER TABLE docs_blocks DROP CONSTRAINT docs_blocks_kind_check,
         ADD CONSTRAINT docs_blocks_kind_check CHECK ((%s) OR kind = ''toc'')',
        allowed
    );
END $$;

-- 제목은 문서의 현재 블록에서 읽는다. 목차에 본문과 서식을 복사하지 않는다.
ALTER TABLE docs_blocks ADD CONSTRAINT docs_blocks_empty_toc
    CHECK (kind <> 'toc' OR (body = '' AND marks = '[]'::jsonb));
