ALTER TABLE docs_properties DROP CONSTRAINT docs_property_shape,
    ADD CONSTRAINT docs_property_shape CHECK (
        (kind='title' AND name IS NULL) OR
        (kind IN ('text','number','checkbox','select','multiSelect','status',
                  'date','dateRange','url','email','phone','assignee','location','place',
                  'autoNumber','createdBy','createdAt','editedBy','editedAt') AND name IS NOT NULL AND
         char_length(btrim(name)) BETWEEN 1 AND 80 AND name !~ '[[:cntrl:]]')
    );

-- 좌표 형식을 먼저 검사하고, 부동소수점 반올림 없이 양 끝값까지 허용한다.
CREATE FUNCTION docs_valid_coordinates(pair text) RETURNS boolean
LANGUAGE sql IMMUTABLE STRICT AS $$
    SELECT CASE WHEN pair ~ '^-?[0-9]{1,3}([.][0-9]{1,20})?,-?[0-9]{1,3}([.][0-9]{1,20})?$'
        THEN split_part(pair, ',', 1)::numeric BETWEEN -90 AND 90
         AND split_part(pair, ',', 2)::numeric BETWEEN -180 AND 180
        ELSE false END
$$;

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
            WHEN 'location' THEN docs_valid_coordinates(value #>> '{}')
            WHEN 'place' THEN char_length(split_part(value #>> '{}', E'\n', 1)) BETWEEN 1 AND 200
                AND split_part(value #>> '{}', E'\n', 1) !~ '[[:cntrl:]]'
                AND split_part(value #>> '{}', E'\n', 1) ~ '[^[:space:]]'
                AND (strpos(value #>> '{}', E'\n') = 0 OR
                    docs_valid_coordinates(substr(value #>> '{}', strpos(value #>> '{}', E'\n') + 1)))
            ELSE false
        END)
    );
