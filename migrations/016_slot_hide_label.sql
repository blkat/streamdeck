-- Touche sans nom ni bandeau (seulement l image ou l icone).
ALTER TABLE slots ADD COLUMN hide_label INTEGER NOT NULL DEFAULT 0;
