-- 앞선 마이그레이션이 허용한 종류는 그대로 두고 다단과 탭을 추가한다.
DO $$
DECLARE
    allowed text;
BEGIN
    SELECT pg_get_expr(conbin, conrelid) INTO STRICT allowed
      FROM pg_constraint
     WHERE conrelid = 'docs_blocks'::regclass AND conname = 'docs_blocks_kind_check';
    EXECUTE format(
        'ALTER TABLE docs_blocks DROP CONSTRAINT docs_blocks_kind_check,
         ADD CONSTRAINT docs_blocks_kind_check CHECK ((%s) OR kind IN (''columns'',''tabs'',''column'',''tab''))',
        allowed
    );
END $$;

-- 이름은 단과 탭의 본문에만 보관한다. 부모는 복제할 때 두 번째 문장에서 연결한다.
ALTER TABLE docs_blocks ADD CONSTRAINT docs_layout_body CHECK (
    kind NOT IN ('columns','tabs','column','tab') OR (
        marks='[]'::jsonb AND
        CASE WHEN kind IN ('columns','tabs') THEN body=''
             ELSE char_length(btrim(body)) BETWEEN 1 AND 80 AND body !~ '[[:cntrl:]]' END
    )
);
