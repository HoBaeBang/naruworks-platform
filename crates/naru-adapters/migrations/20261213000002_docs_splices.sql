-- 기존 문단 전체 교체 기록은 범위가 없다. 해당 경계를 넘는 편집은 재동기화한다.
ALTER TABLE docs_changes
    ADD COLUMN input_start INTEGER,
    ADD COLUMN input_end INTEGER,
    ADD COLUMN applied_start INTEGER,
    ADD COLUMN inserted_units INTEGER,
    ADD COLUMN inserted_sha256 BYTEA,
    ADD COLUMN previous_block_seq BIGINT,
    ADD CONSTRAINT docs_changes_splice_shape CHECK (
        num_nonnulls(input_start, input_end, applied_start, inserted_units, inserted_sha256, previous_block_seq) = 0
        OR (
            num_nonnulls(input_start, input_end, applied_start, inserted_units, inserted_sha256, previous_block_seq) = 6
            AND input_start BETWEEN 0 AND 65536 AND input_end BETWEEN input_start AND 65536
            AND applied_start BETWEEN 0 AND 65536 AND inserted_units BETWEEN 0 AND 65536
            AND octet_length(inserted_sha256) = 32 AND previous_block_seq BETWEEN 0 AND seq - 1
        )
    );

CREATE INDEX docs_changes_block_seq_idx ON docs_changes (document_id, block_id, seq);
