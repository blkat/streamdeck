//! Touches Alarme : armement, surveillance, déclenchement.

#[allow(unused_imports)]
use super::*;

impl Application {
    pub(super) fn toggle_alarm_armed(&self, slot: &Slot) -> Result<()> {
        let mut updated = slot.clone();
        if updated.alarm_armed {
            updated.alarm_armed = false;
            updated.alarm_armed_at_ms = None;
        } else {
            if updated.sound_id.is_none() {
                return Ok(());
            }
            if is_timer_mode(&updated.alarm_mode) {
                let mins = updated.alarm_minutes.unwrap_or(0);
                if mins <= 0 {
                    return Ok(());
                }
                updated.alarm_armed = true;
                updated.alarm_armed_at_ms = Some(now_ms());
            } else {
                let has_time = updated
                    .alarm_time
                    .as_deref()
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
                    .is_some();
                if !has_time {
                    return Ok(());
                }
                updated.alarm_armed = true;
                updated.alarm_armed_at_ms = None;
            }
        }
        self.repo.upsert_slot(&updated)?;
        self.refresh_grid()?;
        Ok(())
    }

    pub(super) fn disarm_timer_slot(&self, slot: &Slot) {
        let mut updated = slot.clone();
        updated.alarm_armed = false;
        updated.alarm_armed_at_ms = None;
        let _ = self.repo.upsert_slot(&updated);
        let _ = self.refresh_grid();
    }

    pub(super) fn start_alarm_poll(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        let timer = Timer::default();
        timer.start(TimerMode::Repeated, Duration::from_secs(1), move || {
            let Some(app) = weak.upgrade() else {
                return;
            };
            app.poll_alarms();
            app.tick_key_states();
        });
        *self.alarm_poll.borrow_mut() = Some(timer);
    }

    pub(super) fn poll_alarms(&self) {
        self.alarm_tracker.borrow_mut().reset_if_new_day();
        let Ok(slots) = self.repo.list_alarm_slots() else {
            return;
        };
        for slot in slots {
            if is_timer_mode(&slot.alarm_mode) {
                if self.alarm_tracker.borrow_mut().should_fire_timer(&slot) {
                    self.trigger_alarm(&slot);
                    self.disarm_timer_slot(&slot);
                }
            } else if let Some(ref hm) = slot.alarm_time {
                if slot.alarm_armed
                    && self
                        .alarm_tracker
                        .borrow_mut()
                        .should_fire_clock(&slot, hm)
                {
                    self.trigger_alarm(&slot);
                }
            }
        }
    }

    pub(super) fn trigger_alarm(&self, slot: &Slot) {
        let label = slot
            .label
            .clone()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Alarme".into());
        let time = if is_timer_mode(&slot.alarm_mode) {
            format!(
                "⏱ {} min",
                slot.alarm_minutes
                    .map(|m| m.to_string())
                    .unwrap_or_else(|| "?".into())
            )
        } else {
            slot.alarm_time.clone().unwrap_or_default()
        };
        self.ui.set_alarm_popup_label(label.into());
        self.ui.set_alarm_popup_time(time.clone().into());
        self.ui.set_show_alarm_popup(true);
        self.ui.set_window_always_on_top(true);
        let _ = self.ui.window().show();

        if let Some(sid) = slot.sound_id {
            if let Ok(sound) = self.repo.get_sound(sid) {
                let title = slot.label.clone().unwrap_or_else(|| sound.title.clone());
                let _ = self.play_sound(&sound, slot.slot_volume, &title);
            }
        }
        self.set_status(SharedString::from(crate::i18n::tr(&format!("Alarm {time}"), &format!("Alarme {time}"))));
    }

    pub(super) fn dismiss_alarm_popup(&self) {
        self.ui.set_show_alarm_popup(false);
        self.apply_always_on_top_setting();
        self.audio().stop_all();
    }

    pub(super) fn test_alarm_from_editor(&self) -> Result<()> {
        let Some((row, col)) = *self.editing_slot.borrow() else {
            return Ok(());
        };
        let page_id = self.nav.borrow().current();
        let label = self.ui.get_slot_editor_label().to_string();
        let mode = self.ui.get_slot_editor_alarm_mode().to_string();
        let (alarm_time, alarm_minutes) = if is_timer_mode(&mode) {
            let Some(mins) = self.parse_editor_alarm_minutes() else {
                self.set_status(SharedString::from(crate::i18n::tr("Invalid duration", "Durée invalide")));
                return Ok(());
            };
            (None, Some(mins))
        } else {
            let h = self.ui.get_slot_editor_alarm_hour_index();
            let m = self.ui.get_slot_editor_alarm_minute_index();
            let Some(hm) = alarm_time_from_indices(h, m) else {
                self.set_status(SharedString::from(crate::i18n::tr("Invalid time", "Heure invalide")));
                return Ok(());
            };
            (Some(hm), None)
        };
        let sound_id = self.editor_sound_id()?;
        let slot = Slot {
            page_id,
            row,
            col,
            kind: SlotKind::Alarm,
            label: if label.is_empty() {
                Some("Test alarme".into())
            } else {
                Some(label)
            },
            image_path: None,
            slot_appearance: "color".to_string(),
            sound_id,
            child_page_id: None,
            slot_volume: 1.0,
            color_hex: None,
            script_command: None,
            script_shell: None,
            alarm_time,
            alarm_mode: mode,
            alarm_minutes,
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
        };
        self.trigger_alarm(&slot);
        Ok(())
    }
}
