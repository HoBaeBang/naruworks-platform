-- 비회원 공개 링크 소유자 재조회(주소 복사)용 암호화 키 컬럼 추가 (원문 DB 미저장)
ALTER TABLE public_file_links
    ADD COLUMN IF NOT EXISTS link_key_sealed BYTEA;
