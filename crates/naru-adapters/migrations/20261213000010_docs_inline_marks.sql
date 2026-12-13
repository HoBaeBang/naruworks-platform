-- 본문은 평문으로 유지하고 UTF-16 범위와 서식 속성만 별도 보관한다.
ALTER TABLE docs_blocks ADD COLUMN marks jsonb NOT NULL DEFAULT '[]'::jsonb,
    ADD CONSTRAINT docs_blocks_marks_array CHECK (
        jsonb_typeof(marks) = 'array' AND jsonb_array_length(marks) <= 512
        AND (kind <> 'divider' OR marks = '[]'::jsonb)
    );
