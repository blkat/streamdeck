-- Touches Application (lancer une appli, un fichier, un site) et OBS (piloter OBS Studio).
ALTER TABLE slots ADD COLUMN app_target TEXT;
ALTER TABLE slots ADD COLUMN app_focus INTEGER NOT NULL DEFAULT 1;
ALTER TABLE slots ADD COLUMN obs_action TEXT;
ALTER TABLE slots ADD COLUMN obs_target TEXT;
ALTER TABLE slots ADD COLUMN obs_source TEXT;
