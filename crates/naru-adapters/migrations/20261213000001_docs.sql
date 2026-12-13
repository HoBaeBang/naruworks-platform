-- 4.1 문단 저장 검증용 구조. 서비스 등록과 기존 파일 변환은 수행하지 않는다.
CREATE TABLE docs_documents (
    id UUID PRIMARY KEY,
    file_id UUID NOT NULL UNIQUE REFERENCES drive_files(item_id) ON DELETE CASCADE,
    schema_version INTEGER NOT NULL DEFAULT 1 CHECK (schema_version > 0),
    head_seq BIGINT NOT NULL DEFAULT 0 CHECK (head_seq >= 0)
);

CREATE TABLE docs_blocks (
    document_id UUID NOT NULL REFERENCES docs_documents(id) ON DELETE CASCADE,
    id UUID NOT NULL,
    position INTEGER NOT NULL CHECK (position >= 0),
    body TEXT NOT NULL CHECK (octet_length(body) <= 65536),
    last_seq BIGINT NOT NULL DEFAULT 0 CHECK (last_seq >= 0),
    PRIMARY KEY (document_id, id),
    UNIQUE (document_id, position)
);

CREATE TABLE docs_changes (
    document_id UUID NOT NULL REFERENCES docs_documents(id) ON DELETE CASCADE,
    seq BIGINT NOT NULL CHECK (seq > 0),
    actor_id UUID NOT NULL,
    change_id UUID NOT NULL,
    block_id UUID NOT NULL,
    base_seq BIGINT NOT NULL CHECK (base_seq >= 0 AND base_seq < seq),
    body TEXT NOT NULL CHECK (octet_length(body) <= 65536),
    body_sha256 BYTEA NOT NULL CHECK (octet_length(body_sha256) = 32),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (document_id, seq),
    UNIQUE (document_id, actor_id, change_id)
);
