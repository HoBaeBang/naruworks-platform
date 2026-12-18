-- 댓글은 멘션 유형만 남긴다. 개인 수신 기록은 편집자 그룹에 한해서만 여러 명을 허용한다.
ALTER TABLE docs_thread_comments ADD COLUMN editor_mention BOOLEAN NOT NULL DEFAULT FALSE,
    ADD CONSTRAINT docs_editor_mention_check CHECK (NOT editor_mention OR mentioned);
ALTER TABLE docs_comment_mentions
    ADD COLUMN editor_mention BOOLEAN NOT NULL DEFAULT FALSE,
    DROP CONSTRAINT docs_comment_mentions_pkey,
    ADD PRIMARY KEY (document_id,comment_id,recipient_id);
CREATE UNIQUE INDEX docs_individual_mention ON docs_comment_mentions(document_id,comment_id)
    WHERE NOT editor_mention;

-- 원문을 계속 열 수 있는 보기 회원으로 바뀌어도 편집자 그룹 수신분은 되살아나지 않는다.
CREATE FUNCTION docs_leave_editor_group() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
    DELETE FROM docs_comment_mentions WHERE recipient_id=OLD.grantee_member_id AND editor_mention
        AND document_id=(SELECT id FROM docs_documents WHERE file_id=OLD.file_id);
    RETURN NULL;
END $$;
CREATE TRIGGER docs_leave_editor_group AFTER UPDATE OF role ON member_file_shares
    FOR EACH ROW WHEN (OLD.role='edit' AND NEW.role<>'edit') EXECUTE FUNCTION docs_leave_editor_group();

CREATE OR REPLACE VIEW docs_inbox AS
SELECT * FROM docs_subscription_inbox
UNION ALL
SELECT n.id,n.document_id,n.recipient_id,c.created_at,n.read_at,
    CASE WHEN n.editor_mention THEN 'editorMention' ELSE 'mention' END,t.page_id,c.id,t.property_id
FROM docs_comment_mentions n
JOIN docs_thread_comments c ON c.document_id=n.document_id AND c.id=n.comment_id
JOIN docs_threads t ON t.document_id=c.document_id AND t.id=c.thread_id AND NOT t.property_deleted
JOIN members m ON m.id=n.recipient_id AND NOT m.suspended AND m.withdrawn_at IS NULL AND m.purged_at IS NULL
WHERE docs_comment_page_visible(n.document_id,t.page_id,n.recipient_id)
AND (NOT n.editor_mention OR EXISTS (
    SELECT 1 FROM docs_documents d JOIN member_file_shares s ON s.file_id=d.file_id
    WHERE d.id=n.document_id AND s.grantee_member_id=n.recipient_id AND s.role='edit'
));
