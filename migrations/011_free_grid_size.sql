-- Grille de taille libre : on retire les limites « row < 3 » et « col < 5 ».
-- SQLite ne sait pas modifier une contrainte CHECK : on reconstruit la table
-- en recopiant toutes les touches (rien n'est perdu).
PRAGMA foreign_keys = OFF;

CREATE TABLE slots_new (
    page_id INTEGER NOT NULL REFERENCES pages(id) ON DELETE CASCADE,
    row INTEGER NOT NULL CHECK (row >= 0),
    col INTEGER NOT NULL CHECK (col >= 0),
    kind TEXT NOT NULL DEFAULT 'empty',
    label TEXT,
    image_path TEXT,
    sound_id INTEGER REFERENCES sounds(id) ON DELETE SET NULL,
    child_page_id INTEGER REFERENCES pages(id) ON DELETE SET NULL,
    slot_volume REAL NOT NULL DEFAULT 1.0,
    color_hex TEXT,
    script_command TEXT,
    alarm_time TEXT,
    alarm_mode TEXT NOT NULL DEFAULT 'clock',
    alarm_minutes INTEGER,
    alarm_armed INTEGER NOT NULL DEFAULT 0,
    alarm_armed_at_ms INTEGER,
    slot_appearance TEXT NOT NULL DEFAULT 'color',
    script_shell TEXT,
    shortcut_key TEXT,
    PRIMARY KEY (page_id, row, col)
);

INSERT INTO slots_new (
    page_id, row, col, kind, label, image_path, sound_id, child_page_id, slot_volume,
    color_hex, script_command, alarm_time, alarm_mode, alarm_minutes, alarm_armed,
    alarm_armed_at_ms, slot_appearance, script_shell, shortcut_key
)
SELECT
    page_id, row, col, kind, label, image_path, sound_id, child_page_id, slot_volume,
    color_hex, script_command, alarm_time, alarm_mode, alarm_minutes, alarm_armed,
    alarm_armed_at_ms, slot_appearance, script_shell, shortcut_key
FROM slots;

DROP TABLE slots;
ALTER TABLE slots_new RENAME TO slots;

PRAGMA foreign_keys = ON;

INSERT OR IGNORE INTO settings (key, value) VALUES ('grid_rows', '3');
INSERT OR IGNORE INTO settings (key, value) VALUES ('grid_cols', '5');
INSERT OR IGNORE INTO settings (key, value) VALUES ('show_home_key', '1');
INSERT OR IGNORE INTO settings (key, value) VALUES ('show_back_key', '1');
