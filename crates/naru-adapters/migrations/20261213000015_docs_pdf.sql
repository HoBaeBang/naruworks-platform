-- 기존 첨부는 실제 파일 헤더를 확인하지 않았으므로 파일 카드로 유지한다.
ALTER TABLE docs_attachments ADD COLUMN pdf BOOLEAN NOT NULL DEFAULT false;
