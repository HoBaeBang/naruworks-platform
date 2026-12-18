-- 멘션 여부만 댓글·복원 파일에 남긴다. 개인 수신 기록은 사용자 또는 공유가 사라지면 폐기한다.
ALTER TABLE docs_documents ADD COLUMN mention_scope UUID NOT NULL DEFAULT gen_random_uuid();
ALTER TABLE docs_thread_comments ADD COLUMN mentioned BOOLEAN NOT NULL DEFAULT FALSE;
CREATE TABLE docs_comment_mentions (
    id UUID NOT NULL UNIQUE DEFAULT gen_random_uuid(),
    document_id UUID NOT NULL,
    comment_id UUID NOT NULL,
    recipient_id UUID NOT NULL REFERENCES members(id) ON DELETE CASCADE,
    read_at TIMESTAMPTZ,
    PRIMARY KEY(document_id,comment_id),
    FOREIGN KEY(document_id,comment_id) REFERENCES docs_thread_comments(document_id,id) ON DELETE CASCADE
);
CREATE INDEX docs_mention_receipts ON docs_comment_mentions(recipient_id,document_id);

CREATE FUNCTION docs_comment_page_visible(doc uuid,page uuid,person uuid) RETURNS boolean
LANGUAGE sql STABLE AS $$
SELECT (page IS NULL OR NOT EXISTS (
    WITH RECURSIVE path(id,parent_id,state) AS (
        SELECT id,parent_id,state FROM docs_pages WHERE document_id=doc AND id=page
        UNION
        SELECT p.id,p.parent_id,p.state FROM path a JOIN docs_pages p ON p.id=a.parent_id AND p.document_id=doc
    )
    SELECT 1 FROM path p LEFT JOIN docs_rows r ON r.document_id=doc AND r.page_id=p.id
        LEFT JOIN docs_row_limits l ON l.document_id=doc AND l.row_id=r.id AND l.member_id=person
    WHERE p.state IN ('archived','trashed') OR l.mode='hidden'
));
$$;

CREATE OR REPLACE VIEW docs_active_subscriptions AS
SELECT s.document_id,s.page_id,s.member_id,s.version,i.id AS file_id,i.owner_id,d.head_seq
FROM docs_page_subscriptions s
JOIN docs_documents d ON d.id=s.document_id
JOIN drive_items i ON i.id=d.file_id AND i.trashed_at IS NULL
JOIN members m ON m.id=s.member_id AND NOT m.suspended AND m.withdrawn_at IS NULL AND m.purged_at IS NULL
JOIN members o ON o.id=i.owner_id AND NOT o.suspended AND o.withdrawn_at IS NULL AND o.purged_at IS NULL
WHERE s.enabled AND (i.owner_id=s.member_id OR EXISTS(
    SELECT 1 FROM member_file_shares a WHERE a.file_id=i.id AND a.grantee_member_id=s.member_id
        AND (a.role='edit' OR a.download_allowed)))
AND docs_comment_page_visible(s.document_id,s.page_id,s.member_id);

-- 담당자 선택과 같이 정확한 이름·구분 코드를 사용한다. 작성자·페이지·속성·답글 대상과 공유 시점에 묶는다.
CREATE FUNCTION docs_comment_choices(doc uuid,page uuid,actor uuid,prop uuid,reply uuid)
RETURNS TABLE(member_id uuid,display_name text,label text,choice text)
LANGUAGE sql STABLE AS $$
WITH people AS (
    SELECT i.owner_id AS person,'' AS shared,d.mention_scope
    FROM docs_documents d JOIN drive_items i ON i.id=d.file_id WHERE d.id=doc
    UNION ALL
    SELECT s.grantee_member_id,extract(epoch FROM s.created_at)::text||':'||extract(epoch FROM s.updated_at)::text,d.mention_scope
    FROM docs_documents d JOIN member_file_shares s ON s.file_id=d.file_id
    WHERE d.id=doc AND (s.role='edit' OR s.download_allowed)
), allowed AS (
    SELECT m.id,btrim(coalesce(ms.display_name,m.google_name)) AS name,
        encode(sha256(uuid_send(p.mention_scope)||uuid_send(m.id)),'hex') AS alias,p.shared
    FROM people p JOIN members m ON m.id=p.person LEFT JOIN member_settings ms ON ms.member_id=m.id
    WHERE m.id<>actor AND NOT m.suspended AND m.withdrawn_at IS NULL AND m.purged_at IS NULL
        AND docs_comment_page_visible(doc,page,m.id)
)
SELECT id,name,name||' · '||upper(left(alias,8)),
    encode(sha256(convert_to(jsonb_build_array(alias,actor,page,prop,reply,shared,name)::text,'UTF8')),'hex')
FROM allowed WHERE name<>'' AND name !~ '[@＠[:cntrl:]]'
    AND name !~* '[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}'
    AND length(regexp_replace(name,'[^0-9]','','g'))<7
$$;

CREATE FUNCTION docs_revoke_mentions() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP='DELETE' OR NOT (NEW.role='edit' OR NEW.download_allowed) OR NEW.created_at IS DISTINCT FROM OLD.created_at THEN
        DELETE FROM docs_comment_mentions WHERE recipient_id=OLD.grantee_member_id
            AND document_id=(SELECT id FROM docs_documents WHERE file_id=OLD.file_id);
    END IF;
    RETURN NULL;
END $$;
CREATE TRIGGER docs_revoke_mentions AFTER UPDATE OR DELETE ON member_file_shares
    FOR EACH ROW EXECUTE FUNCTION docs_revoke_mentions();

CREATE FUNCTION docs_purge_mentions() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
    DELETE FROM docs_comment_mentions WHERE recipient_id=OLD.id;
    RETURN NULL;
END $$;
CREATE TRIGGER docs_purge_mentions AFTER UPDATE OF purged_at ON members
    FOR EACH ROW WHEN (NEW.purged_at IS NOT NULL) EXECUTE FUNCTION docs_purge_mentions();

-- 구독 해제는 일반 댓글 알림만 지운다. 멘션 열람은 현재 상위 행·열 판정도 거친다.
ALTER VIEW docs_inbox RENAME TO docs_subscription_inbox;
CREATE VIEW docs_inbox AS
SELECT * FROM docs_subscription_inbox
UNION ALL
SELECT n.id,n.document_id,n.recipient_id,c.created_at,n.read_at,'mention',t.page_id,c.id,t.property_id
FROM docs_comment_mentions n
JOIN docs_thread_comments c ON c.document_id=n.document_id AND c.id=n.comment_id
JOIN docs_threads t ON t.document_id=c.document_id AND t.id=c.thread_id AND NOT t.property_deleted
JOIN members m ON m.id=n.recipient_id AND NOT m.suspended AND m.withdrawn_at IS NULL AND m.purged_at IS NULL
WHERE docs_comment_page_visible(n.document_id,t.page_id,n.recipient_id);
