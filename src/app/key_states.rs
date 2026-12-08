//! État en direct sur les touches : compte à rebours des minuteurs, état d'OBS (scène en
//! cours, micro coupé, live, enregistrement, caméra virtuelle).

#[allow(unused_imports)]
use super::*;
use crate::obs::{ObsAction, ObsState};
use slint::Model;
use std::time::Instant;

/// Intervalle entre deux lectures de l'état d'OBS (plus long quand OBS ne répond pas).
const OBS_POLL_OK: Duration = Duration::from_millis(1500);
const OBS_POLL_FAILED: Duration = Duration::from_secs(10);

impl Application {
    /// Chaque seconde (avec les alarmes) : met à jour les touches de la page affichée et,
    /// si elle a des touches OBS, relit l'état d'OBS en arrière-plan.
    pub(super) fn tick_key_states(self: &Rc<Self>) {
        let Ok(slots) = self.repo.list_slots(self.nav.borrow().current()) else { return };
        self.apply_key_states_to(&slots);

        let inputs: Vec<String> = slots
            .iter()
            .filter(|s| s.kind == SlotKind::Obs && s.obs_action.as_deref() == Some("mute"))
            .filter_map(|s| s.obs_target.clone())
            .collect();
        let wants_obs = slots.iter().any(|s| s.kind == SlotKind::Obs && shows_obs_state(s));
        if !wants_obs || self.obs_state_polling.get() || Instant::now() < self.obs_state_next.get() {
            return;
        }
        self.obs_state_polling.set(true);
        let cfg = self.obs_config();
        self.run_in_background(
            move || crate::obs::query_state(&cfg, &inputs),
            |app, res| {
                let ok = res.is_ok();
                *app.obs_state.borrow_mut() = res.ok();
                app.obs_state_polling.set(false);
                app.obs_state_next.set(Instant::now() + if ok { OBS_POLL_OK } else { OBS_POLL_FAILED });
                app.apply_key_states();
            },
        );
    }

    /// Applique l'état en direct à la grille affichée (sans relire OBS).
    pub(super) fn apply_key_states(&self) {
        if let Ok(slots) = self.repo.list_slots(self.nav.borrow().current()) {
            self.apply_key_states_to(&slots);
        }
    }

    fn apply_key_states_to(&self, slots: &[Slot]) {
        let model = self.ui.get_grid_slots();
        let cols = crate::navigation::grid().cols;
        let now = crate::alarm::now_ms();
        let obs = self.obs_state.borrow();
        for s in slots {
            if s.row < 0 || s.col < 0 || s.col >= cols {
                continue;
            }
            let index = (s.row * cols + s.col) as usize;
            let Some(mut vm) = model.row_data(index) else { continue };
            let (state, text) = key_state(s, obs.as_ref(), now);
            if vm.state.as_str() != state || vm.status_text.as_str() != text {
                vm.state = state.into();
                vm.status_text = text.into();
                model.set_row_data(index, vm);
            }
        }
    }
}

/// Actions OBS dont l'état se voit sur la touche.
fn shows_obs_state(s: &Slot) -> bool {
    matches!(
        s.obs_action.as_deref().and_then(ObsAction::from_setting),
        Some(ObsAction::Scene | ObsAction::Mute | ObsAction::Stream | ObsAction::Record | ObsAction::RecordPause | ObsAction::VirtualCam)
    )
}

/// État d'une touche : (`""` | `"on"` | `"alert"`, petit texte).
fn key_state(s: &Slot, obs: Option<&ObsState>, now_ms: i64) -> (&'static str, String) {
    match s.kind {
        SlotKind::Alarm if s.alarm_armed && is_timer_mode(&s.alarm_mode) => {
            let end = s.alarm_armed_at_ms.unwrap_or(now_ms) + s.alarm_minutes.unwrap_or(0) as i64 * 60_000;
            ("", countdown((end - now_ms).max(0) / 1000))
        }
        SlotKind::Obs => {
            let Some(st) = obs else { return ("", String::new()) };
            let target = s.obs_target.as_deref().unwrap_or("");
            match s.obs_action.as_deref().and_then(ObsAction::from_setting) {
                Some(ObsAction::Scene) if !target.is_empty() && st.scene == target => ("on", String::new()),
                Some(ObsAction::Mute) if st.muted.get(target) == Some(&true) => {
                    ("alert", crate::i18n::tr("MUTED", "MUET"))
                }
                Some(ObsAction::Stream) if st.streaming => ("alert", "LIVE".into()),
                Some(ObsAction::Record) if st.recording => {
                    ("alert", if st.record_paused { "PAUSE".into() } else { "REC".into() })
                }
                Some(ObsAction::RecordPause) if st.record_paused => ("on", "PAUSE".into()),
                Some(ObsAction::VirtualCam) if st.virtualcam => ("on", String::new()),
                _ => ("", String::new()),
            }
        }
        _ => ("", String::new()),
    }
}

/// « 4:05 », « 1:02:03 ».
fn countdown(secs: i64) -> String {
    let (h, m, s) = (secs / 3600, (secs % 3600) / 60, secs % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states_follow_timers_and_obs() {
        assert_eq!(countdown(245), "4:05");
        assert_eq!(countdown(3723), "1:02:03");

        let mut t = Slot::empty(1, 0, 0);
        t.kind = SlotKind::Alarm;
        t.alarm_mode = "timer".into();
        t.alarm_minutes = Some(5);
        t.alarm_armed = true;
        t.alarm_armed_at_ms = Some(1_000_000);
        assert_eq!(key_state(&t, None, 1_000_000 + 60_000).1, "4:00");

        let mut st = ObsState { scene: "Jeu".into(), streaming: true, ..Default::default() };
        st.muted.insert("Micro".into(), true);
        let obs = |action: &str, target: &str| {
            let mut s = Slot::empty(1, 0, 0);
            s.kind = SlotKind::Obs;
            s.obs_action = Some(action.into());
            s.obs_target = Some(target.into());
            s
        };
        assert_eq!(key_state(&obs("scene", "Jeu"), Some(&st), 0).0, "on");
        assert_eq!(key_state(&obs("scene", "Fin"), Some(&st), 0).0, "");
        assert_eq!(key_state(&obs("mute", "Micro"), Some(&st), 0).0, "alert");
        assert_eq!(key_state(&obs("stream", ""), Some(&st), 0).1, "LIVE");
        assert_eq!(key_state(&obs("stream", ""), None, 0).1, "", "OBS absent : rien");
    }
}
