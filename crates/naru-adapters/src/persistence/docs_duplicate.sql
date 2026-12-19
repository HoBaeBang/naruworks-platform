-- $1 문서, $2 원본 페이지, $3 사본 페이지, $4 사본 제목, $5 승인 순번, $6 행 포함 여부.
-- 구조만 복제할 때는 행 페이지와 그 아래 자손을 처음부터 방문하지 않는다.
WITH RECURSIVE tree(src,dst,parent_id,position,title) AS (
    SELECT id,$3::uuid,parent_id,position+1,$4::text
    FROM docs_pages WHERE document_id=$1 AND id=$2
    UNION ALL
    SELECT p.id,gen_random_uuid(),t.dst,p.position,p.title
    FROM tree t JOIN docs_pages p ON p.parent_id=t.src AND p.document_id=$1
    WHERE $6 OR NOT EXISTS (
        SELECT 1 FROM docs_rows r WHERE r.document_id=$1 AND r.page_id=p.id
    )
), new_pages AS (
    INSERT INTO docs_pages(document_id,id,parent_id,position,title)
    SELECT $1,dst,parent_id,position,title FROM tree
), new_styles AS (
    -- 복제 대상인 일반 페이지만, 자손까지 각각의 새 ID에 연결한다.
    INSERT INTO docs_page_styles(document_id,page_id,style)
    SELECT $1,t.dst,s.style FROM tree t
    JOIN docs_page_styles s ON s.document_id=$1 AND s.page_id=t.src
), sources AS MATERIALIZED (
    SELECT d.id AS src,gen_random_uuid() AS dst,t.dst AS page_id,d.is_inline,d.structure_locked,d.shared_structure_editable
    FROM tree t JOIN docs_databases d ON d.document_id=$1 AND d.page_id=t.src
), new_sources AS (
    INSERT INTO docs_databases(document_id,id,page_id,is_inline,structure_locked,shared_structure_editable,last_number)
    SELECT $1,dst,page_id,is_inline,structure_locked,shared_structure_editable,
           (SELECT count(*) FROM docs_rows r WHERE $6 AND r.document_id=$1 AND r.source_id=s.src)
    FROM sources s
), new_links AS (
    -- 양쪽 원본을 모두 복제한 연결만 새 ID로 옮긴다. 사본에서 외부 원본으로 쓰지 않는다.
    INSERT INTO docs_database_links(document_id,host_id,target_id)
    SELECT $1,h.dst,t.dst FROM docs_database_links l
    JOIN sources h ON h.src=l.host_id JOIN sources t ON t.src=l.target_id
    WHERE l.document_id=$1 ORDER BY l.position
), properties AS MATERIALIZED (
    SELECT p.id AS src,gen_random_uuid() AS dst,s.dst AS source_id,p.kind,p.name,p.position,t.dst AS target_id,p.inverse_id,p.expression,p.input_ids
    FROM sources s JOIN docs_properties p ON p.document_id=$1 AND p.source_id=s.src
    LEFT JOIN sources t ON t.src=p.target_id
    WHERE p.kind<>'relation' OR t.dst IS NOT NULL
), new_properties AS (
    -- position은 자동 발급된다. 원본의 표시 순서대로 제목을 포함한 새 속성을 넣는다.
    INSERT INTO docs_properties(document_id,id,source_id,kind,name,target_id,inverse_id,expression,input_ids)
    SELECT $1,p.dst,p.source_id,p.kind,p.name,p.target_id,i.dst,p.expression,
           CASE WHEN p.input_ids IS NOT NULL THEN ARRAY(
               SELECT COALESCE(c.dst,gen_random_uuid()) FROM unnest(p.input_ids) WITH ORDINALITY u(id,n)
               LEFT JOIN properties c ON c.src=u.id ORDER BY u.n
           ) END
    FROM properties p LEFT JOIN properties i ON i.src=p.inverse_id ORDER BY p.position
), option_ids AS MATERIALIZED (
    SELECT o.id AS src,gen_random_uuid() AS dst,p.source_id,p.dst AS property_id,
           o.kind,o.name,o.position,o.stage
    FROM properties p JOIN docs_property_options o ON o.document_id=$1 AND o.property_id=p.src
), new_options AS (
    INSERT INTO docs_property_options(document_id,id,source_id,property_id,kind,name,position,stage)
    SELECT $1,dst,source_id,property_id,kind,name,position,stage FROM option_ids
), view_ids AS MATERIALIZED (
    SELECT v.id AS src,gen_random_uuid() AS dst,s.dst AS source_id,v.kind,v.name,v.match_any,v.position,v.widgets
    FROM sources s JOIN docs_views v ON v.document_id=$1 AND v.source_id=s.src
    WHERE v.owner_id IS NULL
), new_views AS (
    INSERT INTO docs_views(document_id,source_id,id,kind,name,search,match_any,widgets)
    SELECT $1,source_id,dst,kind,name,'',match_any,widgets FROM view_ids ORDER BY position
), new_rules AS (
    -- 복제 범위 밖 관계처럼 사본에 없는 속성의 조건은 제외한다.
    INSERT INTO docs_view_rules(document_id,source_id,view_id,position,property_id,kind,operator,argument,option_id,color)
    SELECT $1,v.source_id,v.dst,r.position,p.dst,r.kind,r.operator,r.argument,o.dst,r.color
    FROM view_ids v JOIN docs_view_rules r ON r.document_id=$1 AND r.view_id=v.src
    JOIN properties p ON p.src=r.property_id AND p.source_id=v.source_id
    LEFT JOIN option_ids o ON o.src=r.option_id
), template_ids AS MATERIALIZED (
    SELECT t.id AS src,gen_random_uuid() AS dst,s.src AS old_source,s.dst AS source_id,t.name,t.title,t.body
    FROM sources s JOIN docs_row_templates t ON t.document_id=$1 AND t.source_id=s.src
), new_templates AS (
    INSERT INTO docs_row_templates(document_id,source_id,id,name,title,body,defined_seq)
    SELECT $1,source_id,dst,name,title,body,$5 FROM template_ids
), new_defaults AS (
    INSERT INTO docs_row_template_fields(document_id,source_id,template_id,property_id,kind,argument,option_id)
    SELECT $1,t.source_id,t.dst,p.dst,f.kind,f.argument,o.dst
    FROM template_ids t JOIN docs_row_template_fields f
      ON f.document_id=$1 AND f.source_id=t.old_source AND f.template_id=t.src
    JOIN properties p ON p.src=f.property_id AND p.source_id=t.source_id
    LEFT JOIN option_ids o ON o.src=f.option_id AND o.property_id=p.dst
), new_buttons AS (
    -- 복제한 원본의 필드와 선택지만 사용한다. 검증과 실행 이력은 복제하지 않는다.
    INSERT INTO docs_buttons(document_id,source_id,property_id,field_id,field_kind,argument,option_id,paused,defined_seq)
    SELECT $1,p.source_id,p.dst,f.dst,b.field_kind,b.argument,o.dst,b.paused,$5
    FROM properties p JOIN docs_buttons b ON b.document_id=$1 AND b.property_id=p.src
    JOIN properties f ON f.src=b.field_id AND f.source_id=p.source_id
    LEFT JOIN option_ids o ON o.src=b.option_id
), new_limits AS (
    -- 공유가 회수된 회원의 제한도 새 속성에 연결한다. 공유 허가 자체는 생성하지 않는다.
    INSERT INTO docs_column_limits(document_id,source_id,property_id,kind,member_id,mode,changed_seq)
    SELECT $1,p.source_id,p.dst,p.kind,c.member_id,c.mode,c.changed_seq
    FROM properties p JOIN docs_column_limits c ON c.document_id=$1 AND c.property_id=p.src
), row_ids AS MATERIALIZED (
    SELECT r.id AS src,gen_random_uuid() AS dst,s.dst AS source_id,
           s.page_id AS source_page_id,t.dst AS page_id,
           row_number() OVER (PARTITION BY s.dst ORDER BY r.row_number) AS n
    FROM sources s JOIN docs_rows r ON r.document_id=$1 AND r.source_id=s.src
    JOIN tree t ON t.src=r.page_id
), new_rows AS (
    INSERT INTO docs_rows(document_id,id,source_id,source_page_id,page_id,row_number,created_seq,edited_seq)
    SELECT $1,dst,source_id,source_page_id,page_id,n,$5,$5 FROM row_ids
), new_row_limits AS (
    INSERT INTO docs_row_limits(document_id,source_id,row_id,member_id,mode,changed_seq)
    SELECT $1,r.source_id,r.dst,c.member_id,c.mode,$5
    FROM row_ids r JOIN docs_row_limits c ON c.document_id=$1 AND c.row_id=r.src
), sprint_ids AS MATERIALIZED (
    SELECT t.id AS src,gen_random_uuid() AS dst,s.src AS old_source,s.dst AS source_id,
           t.name,t.starts_on,t.ends_on,t.state
    FROM sources s JOIN docs_sprints t ON t.document_id=$1 AND t.source_id=s.src
), new_sprints AS (
    INSERT INTO docs_sprints(document_id,source_id,id,name,starts_on,ends_on,state)
    SELECT $1,source_id,dst,name,starts_on,ends_on,state FROM sprint_ids WHERE $6
), new_sprint_rows AS (
    INSERT INTO docs_sprint_rows(document_id,source_id,row_id,sprint_id)
    SELECT $1,r.source_id,r.dst,s.dst
    FROM docs_sprint_rows a JOIN row_ids r ON r.src=a.row_id
    JOIN sprint_ids s ON s.src=a.sprint_id AND s.old_source=a.source_id
    WHERE a.document_id=$1
), new_task_links AS (
    INSERT INTO docs_task_links(document_id,source_id,row_id,related_id,kind,date_by,date_kind)
    SELECT $1,r.source_id,r.dst,t.dst,l.kind,p.dst,l.date_kind
    FROM docs_task_links l JOIN row_ids r ON r.src=l.row_id JOIN row_ids t ON t.src=l.related_id
    LEFT JOIN properties p ON p.src=l.date_by
    WHERE l.document_id=$1
), new_selections AS (
    INSERT INTO docs_option_values(document_id,source_id,row_id,property_id,kind,option_id)
    SELECT $1,r.source_id,r.dst,o.property_id,o.kind,o.dst
    FROM row_ids r JOIN docs_option_values v ON v.document_id=$1 AND v.row_id=r.src
    JOIN option_ids o ON o.src=v.option_id AND o.source_id=r.source_id
), new_edges AS (
    -- 새 속성 ID의 대소 관계는 원본과 다를 수 있으므로 두 방향 중 하나를 다시 선택한다.
    INSERT INTO docs_relation_edges(document_id,source_id,property_id,row_id,target_id,inverse_id,related_id)
    SELECT $1,p.source_id,p.dst,r.dst,p.target_id,i.dst,t.dst
    FROM properties p JOIN properties i ON i.src=p.inverse_id AND p.dst<i.dst
    JOIN docs_relation_values v ON v.document_id=$1 AND v.property_id=p.src
    JOIN row_ids r ON r.src=v.row_id JOIN row_ids t ON t.src=v.related_id
), new_files AS (
    INSERT INTO docs_property_files(document_id,source_id,row_id,property_id,attachment_id)
    SELECT $1,r.source_id,r.dst,p.dst,f.attachment_id FROM row_ids r
    JOIN docs_property_files f ON f.document_id=$1 AND f.row_id=r.src
    JOIN properties p ON p.src=f.property_id AND p.source_id=r.source_id
), new_assignees AS (
    INSERT INTO docs_assignees(document_id,source_id,row_id,property_id,member_id)
    SELECT $1,r.source_id,r.dst,p.dst,a.member_id FROM row_ids r
    JOIN docs_assignees a ON a.document_id=$1 AND a.row_id=r.src
    JOIN properties p ON p.src=a.property_id AND p.source_id=r.source_id
), new_values AS (
    INSERT INTO docs_property_values(document_id,source_id,row_id,property_id,kind,value)
    SELECT $1,r.source_id,r.dst,p.dst,v.kind,v.value
    FROM row_ids r JOIN docs_property_values v ON v.document_id=$1 AND v.row_id=r.src
    JOIN properties p ON p.src=v.property_id AND p.source_id=r.source_id
), ids AS MATERIALIZED (
    SELECT b.id AS src,gen_random_uuid() AS dst,t.dst AS new_page
    FROM docs_blocks b JOIN tree t ON b.page_id=t.src
    WHERE b.document_id=$1
)
INSERT INTO docs_blocks(document_id,page_id,id,parent_id,position,body,kind,language,
                        checked,marks,cells,attachment_id,image,media,last_seq)
SELECT $1,i.new_page,i.dst,parent.dst,b.position,b.body,b.kind,b.language,
       b.checked,b.marks,b.cells,b.attachment_id,b.image,b.media,$5
FROM ids i JOIN docs_blocks b ON b.document_id=$1 AND b.id=i.src
LEFT JOIN ids parent ON parent.src=b.parent_id AND parent.new_page=i.new_page
