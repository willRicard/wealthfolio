-- Original text remains in notes and description. Their prior split cannot
-- be recovered for rows with an independently edited description.
ALTER TABLE activities ADD COLUMN detailed_notes TEXT CHECK(detailed_notes IS NULL OR length(detailed_notes) <= 20000);
