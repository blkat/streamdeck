-- Options de lecture par touche Son : boucle et fondus (0 = pas de fondu).
ALTER TABLE slots ADD COLUMN loop_playback INTEGER NOT NULL DEFAULT 0;
ALTER TABLE slots ADD COLUMN fade_in_ms INTEGER NOT NULL DEFAULT 0;
ALTER TABLE slots ADD COLUMN fade_out_ms INTEGER NOT NULL DEFAULT 0;
