-- 관리자 변경과 같은 트랜잭션에서 버전을 교체한다. 롤백 시 이전 버전도 복구된다.
CREATE TABLE catalog_revision (
    singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    revision uuid NOT NULL DEFAULT gen_random_uuid()
);
INSERT INTO catalog_revision DEFAULT VALUES;

CREATE FUNCTION bump_catalog_revision() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    UPDATE catalog_revision SET revision = gen_random_uuid();
    RETURN NULL;
END;
$$;

CREATE TRIGGER refresh_category_revision
AFTER INSERT OR UPDATE OR DELETE OR TRUNCATE ON categories
FOR EACH STATEMENT EXECUTE FUNCTION bump_catalog_revision();

CREATE TRIGGER refresh_service_revision
AFTER INSERT OR UPDATE OR DELETE OR TRUNCATE ON services
FOR EACH STATEMENT EXECUTE FUNCTION bump_catalog_revision();
