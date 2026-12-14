-- 원본은 첨부 ID로 공유하고 재생 형식과 대체 설명은 블록과 함께 복원한다.
ALTER TABLE docs_blocks ADD COLUMN media JSONB,
    ADD CONSTRAINT docs_blocks_media_shape CHECK (
        media IS NULL OR (
            kind = 'attachment' AND image IS NULL
            AND jsonb_typeof(media) = 'object' AND media ?& ARRAY['mime', 'description']
            AND jsonb_typeof(media->'description') = 'string'
            AND length(media->>'description') <= 1000
            AND jsonb_typeof(media->'mime') = 'string'
            AND media->>'mime' IN ('video/mp4','video/webm','video/quicktime','video/ogg',
                'audio/mp4','audio/mpeg','audio/aac','audio/ogg','audio/wav','audio/flac')
        )
    );
