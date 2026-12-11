-- The description migration copies legacy CSV notes. For rows with detailed
-- notes, keep the short text as the description and the receipt text as notes.
-- If these fields already diverged, keep both pieces of note text.
UPDATE activities
SET notes = CASE
        WHEN notes IS NULL OR notes = '' OR notes = description OR notes = detailed_notes
            OR description IS NULL THEN detailed_notes
        ELSE notes || char(10, 10) || detailed_notes
    END,
    description = COALESCE(description, NULLIF(notes, ''))
WHERE detailed_notes IS NOT NULL AND detailed_notes <> '';

-- Transform each pending event's own values, as in the description migration.
UPDATE sync_outbox
SET payload = json_set(
    payload,
    '$.notes', CASE
        WHEN COALESCE(json_extract(payload, '$.notes'), '') = ''
            OR json_extract(payload, '$.notes') = json_extract(payload, '$.description')
            OR json_extract(payload, '$.notes') = json_extract(payload, '$.detailed_notes')
            OR json_extract(payload, '$.description') IS NULL
            THEN json_extract(payload, '$.detailed_notes')
        ELSE json_extract(payload, '$.notes') || char(10, 10) || json_extract(payload, '$.detailed_notes')
    END,
    '$.description', COALESCE(json_extract(payload, '$.description'), NULLIF(json_extract(payload, '$.notes'), ''))
)
WHERE entity = 'activity' AND op IN ('create', 'update') AND status = 'pending'
    AND CASE WHEN json_valid(payload) THEN json_extract(payload, '$.detailed_notes') <> '' END;

UPDATE sync_outbox
SET payload = json_remove(payload, '$.detailed_notes')
WHERE entity = 'activity' AND op IN ('create', 'update') AND status = 'pending'
    AND CASE WHEN json_valid(payload) THEN json_type(payload, '$.detailed_notes') IS NOT NULL END;

ALTER TABLE activities DROP COLUMN detailed_notes;
