-- 기존 속성 ID·값·권한을 유지한다. 날짜와 기간은 시간대가 없는 ISO 문자열이다.
ALTER TABLE docs_properties DROP CONSTRAINT docs_property_shape,
    ADD CONSTRAINT docs_property_shape CHECK (
        (kind='title' AND name IS NULL) OR
        (kind IN ('text','number','checkbox','select','multiSelect','status',
                  'date','dateRange','url','email','phone') AND name IS NOT NULL AND
         char_length(btrim(name)) BETWEEN 1 AND 80 AND name !~ '[[:cntrl:]]')
    );

ALTER TABLE docs_property_values DROP CONSTRAINT docs_property_values_check,
    ADD CONSTRAINT docs_property_values_check CHECK (
        (kind='checkbox' AND jsonb_typeof(value)='boolean') OR
        (jsonb_typeof(value)='string' AND CASE kind
            WHEN 'text' THEN char_length(value #>> '{}') BETWEEN 1 AND 2048
            WHEN 'number' THEN char_length(value #>> '{}')<=128 AND value #>> '{}' ~ '^-?[0-9]+([.][0-9]+)?$'
            WHEN 'date' THEN value #>> '{}' ~ '^[0-9]{4}-[0-9]{2}-[0-9]{2}$'
                AND pg_input_is_valid(value #>> '{}','date')
            WHEN 'dateRange' THEN value #>> '{}' ~ '^[0-9]{4}-[0-9]{2}-[0-9]{2}/[0-9]{4}-[0-9]{2}-[0-9]{2}$'
                AND pg_input_is_valid(left(value #>> '{}',10),'date')
                AND pg_input_is_valid(right(value #>> '{}',10),'date')
                AND left(value #>> '{}',10) <= right(value #>> '{}',10)
            WHEN 'url' THEN char_length(value #>> '{}')<=2048 AND value #>> '{}' ~* '^https?://[^/?#@[:space:]]+([/?#]|$)'
            WHEN 'email' THEN char_length(value #>> '{}')<=254 AND value #>> '{}' ~ '^[^@[:space:]]+@[^@[:space:]]+[.][^@[:space:]]+$'
            WHEN 'phone' THEN char_length(value #>> '{}')<=40 AND value #>> '{}' ~ '^[+]?[0-9() .-]+$'
                AND char_length(regexp_replace(value #>> '{}','[^0-9]','','g')) BETWEEN 3 AND 15
            ELSE false
        END)
    );
