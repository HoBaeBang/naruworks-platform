-- 복제한 첨부가 원본을 공유해도 문맥에 따른 설명은 블록별로 유지한다.
ALTER TABLE docs_blocks ADD COLUMN image JSONB,
    ADD CONSTRAINT docs_blocks_image_shape CHECK (
        image IS NULL OR (
            kind = 'attachment' AND jsonb_typeof(image) = 'object'
            AND image ?& ARRAY['alt', 'caption']
            AND jsonb_typeof(image->'alt') = 'string'
            AND jsonb_typeof(image->'caption') = 'string'
            AND length(image->>'alt') <= 500 AND length(image->>'caption') <= 1000
        )
    );
