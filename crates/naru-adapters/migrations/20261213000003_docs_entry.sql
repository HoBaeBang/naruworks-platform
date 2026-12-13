-- 전환 승인 전에는 신규 서비스를 노출하지 않고 기존 카테고리를 따른다.
INSERT INTO services (id, slug, name, category_id, kind, visible)
SELECT gen_random_uuid(), 'naru-docs', '나루닥스', category_id, 'native', false
FROM services WHERE slug = 'litpage'
ON CONFLICT (slug) DO NOTHING;

CREATE TABLE docs_storage_folders (
    member_id UUID PRIMARY KEY REFERENCES members(id) ON DELETE CASCADE,
    folder_item_id UUID NOT NULL REFERENCES drive_items(id) ON DELETE CASCADE
);

-- 복원 패키지 생성 전까지 활성 문서의 UTF-8 본문을 기준으로 용량을 계산한다.
CREATE VIEW docs_drive_entries AS
SELECT d.id AS document_id, d.file_id,
       COALESCE((SELECT SUM(octet_length(b.body)) FROM docs_blocks b WHERE b.document_id = d.id),0)::bigint AS size_bytes
FROM docs_documents d;
