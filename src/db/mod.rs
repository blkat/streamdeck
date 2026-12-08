pub mod models;
pub mod repo;

use crate::paths::AppPaths;
use anyhow::Result;

pub use models::*;
pub use repo::DbRepository;

const MIGRATION_001: &str = include_str!("../../migrations/001_init.sql");
const MIGRATION_002: &str = include_str!("../../migrations/002_slot_color.sql");
const MIGRATION_003: &str = include_str!("../../migrations/003_script_icon.sql");
const MIGRATION_004: &str = include_str!("../../migrations/004_alarm.sql");
const MIGRATION_005: &str = include_str!("../../migrations/005_alarm_timer.sql");
const MIGRATION_006: &str = include_str!("../../migrations/006_capture_source.sql");
const MIGRATION_007: &str = include_str!("../../migrations/007_slot_appearance.sql");
const MIGRATION_008: &str = include_str!("../../migrations/008_script_shell.sql");
const MIGRATION_009: &str = include_str!("../../migrations/009_slot_shortcut.sql");
const MIGRATION_010: &str = include_str!("../../migrations/010_ui_language.sql");
const MIGRATION_011: &str = include_str!("../../migrations/011_free_grid_size.sql");
const MIGRATION_012: &str = include_str!("../../migrations/012_slot_repeat_mode.sql");
const MIGRATION_013: &str = include_str!("../../migrations/013_slot_playback_options.sql");
const MIGRATION_014: &str = include_str!("../../migrations/014_slot_app_obs.sql");
const MIGRATION_015: &str = include_str!("../../migrations/015_slot_action.sql");
const MIGRATION_016: &str = include_str!("../../migrations/016_slot_hide_label.sql");

pub fn init_database(paths: &AppPaths) -> Result<DbRepository> {
    let repo = DbRepository::open(&paths.db)?;
    repo.init_schema_migrations()?;
    repo.bootstrap_legacy_migrations()?;

    if !repo.is_migration_applied(1)? {
        let sql = MIGRATION_001;
        repo.migrate(sql)?;
        repo.mark_migration_applied(1)?;
    }

    if !repo.is_migration_applied(2)? {
        if !repo.slots_have_color_hex()? {
            repo.migrate(MIGRATION_002)?;
        }
        repo.mark_migration_applied(2)?;
    }

    if !repo.is_migration_applied(3)? {
        if !repo.slots_have_script_command()? {
            repo.migrate(MIGRATION_003)?;
        }
        repo.mark_migration_applied(3)?;
    }

    if !repo.is_migration_applied(4)? {
        if !repo.slots_have_alarm_time()? {
            repo.migrate(MIGRATION_004)?;
        }
        repo.mark_migration_applied(4)?;
    }

    if !repo.is_migration_applied(5)? {
        if !repo.slots_have_alarm_mode()? {
            repo.migrate(MIGRATION_005)?;
        }
        repo.mark_migration_applied(5)?;
    }

    if !repo.is_migration_applied(6)? {
        repo.migrate(MIGRATION_006)?;
        repo.mark_migration_applied(6)?;
    }

    if !repo.is_migration_applied(7)? {
        if !repo.slots_have_slot_appearance()? {
            repo.migrate(MIGRATION_007)?;
        }
        repo.mark_migration_applied(7)?;
    }

    if !repo.is_migration_applied(8)? {
        if !repo.slots_have_script_shell()? {
            repo.migrate(MIGRATION_008)?;
        }
        repo.mark_migration_applied(8)?;
    }

    if !repo.is_migration_applied(9)? {
        if !repo.slots_have_shortcut_key()? {
            repo.migrate(MIGRATION_009)?;
        }
        repo.mark_migration_applied(9)?;
    }

    if !repo.is_migration_applied(10)? {
        repo.migrate(MIGRATION_010)?;
        repo.mark_migration_applied(10)?;
    }

    // Grille de taille libre (retire la limite 3×5 de la table des touches).
    if !repo.is_migration_applied(11)? {
        repo.migrate(MIGRATION_011)?;
        repo.mark_migration_applied(11)?;
    }

    // Comportement d'une touche Son quand on rappuie pendant la lecture.
    if !repo.is_migration_applied(12)? {
        if !repo.slots_have_column("repeat_mode")? {
            repo.migrate(MIGRATION_012)?;
        }
        repo.mark_migration_applied(12)?;
    }

    // Boucle et fondus par touche Son.
    if !repo.is_migration_applied(13)? {
        if !repo.slots_have_column("loop_playback")? {
            repo.migrate(MIGRATION_013)?;
        }
        repo.mark_migration_applied(13)?;
    }

    // Touches Application et OBS.
    if !repo.is_migration_applied(14)? {
        if !repo.slots_have_column("app_target")? {
            repo.migrate(MIGRATION_014)?;
        }
        repo.mark_migration_applied(14)?;
    }

    // Touches Clavier, Texte et Multi-actions.
    if !repo.is_migration_applied(15)? {
        if !repo.slots_have_column("action")? {
            repo.migrate(MIGRATION_015)?;
        }
        repo.mark_migration_applied(15)?;
    }

    // Touche sans nom ni bandeau.
    if !repo.is_migration_applied(16)? {
        if !repo.slots_have_column("hide_label")? {
            repo.migrate(MIGRATION_016)?;
        }
        repo.mark_migration_applied(16)?;
    }

    repo.ensure_root_page()?;
    Ok(repo)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::AppPaths;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn migration_and_root() {
        let dir = tempdir().unwrap();
        let base = dir.path().to_path_buf();
        fs::create_dir_all(base.join("migrations")).unwrap();
        fs::create_dir_all(base.join("assets/sounds")).unwrap();
        fs::create_dir_all(base.join("assets/images")).unwrap();
        fs::copy(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("migrations/001_init.sql"),
            base.join("migrations/001_init.sql"),
        )
        .unwrap();
        let paths = AppPaths {
            base: base.clone(),
            data: base.clone(),
            db: base.join("test.db"),
            sounds: base.join("assets/sounds"),
            images: base.join("assets/images"),
            logs: base.join("logs"),
            temp: base.join("temp"),
        };
        let repo = init_database(&paths).unwrap();
        assert_eq!(repo.root_page_id().unwrap(), 1);
        init_database(&paths).unwrap();
    }

    fn test_repo() -> (tempfile::TempDir, DbRepository) {
        let dir = tempdir().unwrap();
        let base = dir.path().to_path_buf();
        let paths = AppPaths {
            base: base.clone(),
            data: base.clone(),
            db: base.join("t.db"),
            sounds: base.join("s"),
            images: base.join("i"),
            logs: base.join("l"),
            temp: base.join("tmp"),
        };
        (dir, init_database(&paths).unwrap())
    }

    fn labelled(row: i32, col: i32, label: &str) -> Slot {
        Slot {
            page_id: 1,
            row,
            col,
            kind: SlotKind::Script,
            label: Some(label.into()),
            image_path: None,
            slot_appearance: "color".into(),
            sound_id: None,
            child_page_id: None,
            slot_volume: 1.0,
            color_hex: None,
            script_command: None,
            script_shell: None,
            alarm_time: None,
            alarm_mode: "clock".into(),
            alarm_minutes: None,
            alarm_armed: false,
            alarm_armed_at_ms: None,
            shortcut_key: None,
            repeat_mode: None,
            loop_playback: false,
            fade_in_ms: 0,
            fade_out_ms: 0,
            app_target: None,
            app_focus: true,
            obs_action: None,
            obs_target: None,
            obs_source: None,
            action: None,
            hide_label: false,
        }
    }

    #[test]
    fn swap_moves_to_empty_cell_and_exchanges_keys() {
        let (_d, repo) = test_repo();
        repo.upsert_slot(&labelled(0, 0, "A")).unwrap();
        repo.upsert_slot(&labelled(0, 1, "B")).unwrap();
        // Vers une case vide : la touche se déplace.
        repo.swap_slots(1, (0, 0), (2, 3)).unwrap();
        let at = |r, c| {
            repo.list_slots(1).unwrap().into_iter().find(|s| s.row == r && s.col == c).and_then(|s| s.label)
        };
        assert_eq!(at(0, 0), None);
        assert_eq!(at(2, 3).as_deref(), Some("A"));
        // Entre deux touches : elles s'échangent.
        repo.swap_slots(1, (2, 3), (0, 1)).unwrap();
        assert_eq!(at(0, 1).as_deref(), Some("A"));
        assert_eq!(at(2, 3).as_deref(), Some("B"));
    }

    #[test]
    fn profile_settings_are_separate_and_inherit_common_values() {
        let (_d, repo) = test_repo();
        // Valeur d'avant les profils : sert de base à tous.
        repo.set_setting("show_home_key", "1").unwrap();
        repo.set_setting("ui_language", "fr").unwrap();
        let a = repo.root_page_id().unwrap();
        let b = repo.create_root_page("Stream").unwrap();

        repo.set_profile_scope(Some(a));
        repo.set_setting("show_home_key", "0").unwrap();
        repo.set_setting("ui_language", "en").unwrap(); // commun à tous
        assert_eq!(repo.get_setting("show_home_key").unwrap().as_deref(), Some("0"));

        repo.set_profile_scope(Some(b));
        assert_eq!(repo.get_setting("show_home_key").unwrap().as_deref(), Some("1"), "B hérite de la base");
        assert_eq!(repo.get_setting("ui_language").unwrap().as_deref(), Some("en"));

        // Un nouveau profil reprend les réglages du profil d'où on le crée.
        let c = repo.create_root_page("Jeu").unwrap();
        repo.copy_profile_settings(a, c).unwrap();
        repo.set_profile_scope(Some(c));
        assert_eq!(repo.get_setting("show_home_key").unwrap().as_deref(), Some("0"));
        repo.delete_profile_settings(c).unwrap();
        assert_eq!(repo.get_setting("show_home_key").unwrap().as_deref(), Some("1"));
    }

    #[test]
    fn profiles_are_root_pages_and_delete_cascades() {
        let (_d, repo) = test_repo();
        let p = repo.create_root_page("Stream").unwrap();
        let child = repo.create_child_page(p, "Musique").unwrap();
        let mut s = labelled(0, 0, "X");
        s.page_id = child;
        repo.upsert_slot(&s).unwrap();
        let names: Vec<String> = repo.list_root_pages().unwrap().into_iter().map(|p| p.name).collect();
        assert_eq!(names.len(), 2);
        assert_eq!(names[1], "Stream");
        repo.delete_page_tree(p).unwrap();
        assert_eq!(repo.list_root_pages().unwrap().len(), 1);
        assert!(repo.get_page(child).is_err(), "le sous-dossier part avec le profil");
        assert!(repo.list_slots(child).unwrap().is_empty());
    }
}
