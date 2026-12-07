//! Touche Multi-actions : une suite d'étapes jouées dans l'ordre (son, raccourci, texte,
//! appli, OBS, pause). Enregistrée en JSON dans la colonne `action` de la touche.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Step {
    /// `sound` | `keys` | `text` | `app` | `obs` | `delay`
    pub kind: String,
    /// Son : identifiant ; raccourci : « Ctrl+C » ; texte ; appli : cible ; OBS : action ;
    /// pause : durée en ms.
    #[serde(default)]
    pub value: String,
    /// OBS : scène ou entrée audio visée.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub target: String,
}

impl Step {
    pub fn new(kind: &str, value: impl Into<String>, target: impl Into<String>) -> Self {
        Self { kind: kind.into(), value: value.into(), target: target.into() }
    }

    pub fn sound_id(&self) -> Option<i64> {
        (self.kind == "sound").then(|| self.value.parse().ok()).flatten()
    }

    pub fn delay_ms(&self) -> u64 {
        self.value.parse().unwrap_or(0)
    }
}

pub fn parse_steps(json: Option<&str>) -> Vec<Step> {
    json.and_then(|j| serde_json::from_str(j).ok()).unwrap_or_default()
}

pub fn steps_to_json(steps: &[Step]) -> Option<String> {
    (!steps.is_empty()).then(|| serde_json::to_string(steps).unwrap_or_default())
}

/// Durée d'une pause saisie en secondes (« 0,5 », « 2 ») → ms, bornée à 10 minutes.
pub fn parse_delay_secs(text: &str) -> Option<u64> {
    let v: f64 = text.trim().replace(',', ".").parse().ok()?;
    (v > 0.0).then(|| (v * 1000.0).round().min(600_000.0) as u64)
}

/// Durée en secondes pour l'affichage : « 0,5 s », « 2 s ».
pub fn delay_label(ms: u64) -> String {
    let s = format!("{}", ms as f64 / 1000.0);
    let s = match crate::i18n::current() {
        crate::i18n::Lang::Fr => s.replace('.', ","),
        crate::i18n::Lang::En => s,
    };
    format!("{s} s")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_round_trip_and_delays() {
        let steps = vec![Step::new("keys", "Ctrl+C", ""), Step::new("obs", "scene", "Jeu"), Step::new("delay", "500", "")];
        let json = steps_to_json(&steps).unwrap();
        assert!(!json.contains("\"target\":\"\""));
        assert_eq!(parse_steps(Some(&json)), steps);
        assert!(parse_steps(Some("pas du json")).is_empty());
        assert_eq!(steps_to_json(&[]), None);
        assert_eq!(parse_delay_secs("0,5"), Some(500));
        assert_eq!(parse_delay_secs("2"), Some(2000));
        assert_eq!(parse_delay_secs("0"), None);
        assert_eq!(Step::new("sound", "12", "").sound_id(), Some(12));
    }
}
