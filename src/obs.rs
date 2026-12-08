//! Touches OBS : pilotage d'OBS Studio par son serveur WebSocket (obs-websocket v5,
//! intégré à OBS depuis la version 28 : Outils → Paramètres du serveur WebSocket).
//!
//! Une connexion courte par action : connexion, identification, requête(s), fermeture.
//! En local, c'est quasi instantané et il n'y a pas de connexion à surveiller.

use std::collections::BTreeMap;
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use base64::Engine;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tungstenite::{Message, WebSocket};

use crate::i18n::tr;

pub const DEFAULT_PORT: u16 = 4455;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObsConfig {
    pub host: String,
    pub port: u16,
    pub password: String,
}

impl Default for ObsConfig {
    fn default() -> Self {
        Self { host: "localhost".into(), port: DEFAULT_PORT, password: String::new() }
    }
}

/// Ce que fait une touche OBS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObsAction {
    /// Passer sur une scène.
    Scene,
    /// Couper / rétablir une entrée audio (micro, son du bureau…).
    Mute,
    /// Afficher / masquer une source dans une scène.
    Source,
    Stream,
    Record,
    RecordPause,
    VirtualCam,
    /// Enregistrer les dernières secondes (tampon de relecture).
    ReplaySave,
    /// Changer le texte d'une source Texte (message pour les spectateurs).
    SetText,
}

impl ObsAction {
    pub const ALL: [ObsAction; 9] = [
        ObsAction::Scene,
        ObsAction::Mute,
        ObsAction::Source,
        ObsAction::Stream,
        ObsAction::Record,
        ObsAction::RecordPause,
        ObsAction::VirtualCam,
        ObsAction::ReplaySave,
        ObsAction::SetText,
    ];

    pub fn as_setting(self) -> &'static str {
        match self {
            ObsAction::Scene => "scene",
            ObsAction::Mute => "mute",
            ObsAction::Source => "source",
            ObsAction::Stream => "stream",
            ObsAction::Record => "record",
            ObsAction::RecordPause => "record_pause",
            ObsAction::VirtualCam => "virtualcam",
            ObsAction::ReplaySave => "replay_save",
            ObsAction::SetText => "text",
        }
    }

    pub fn from_setting(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.as_setting() == s)
    }

    /// L'action vise une scène / une entrée (sinon elle s'applique à OBS en entier).
    pub fn needs_target(self) -> bool {
        matches!(self, ObsAction::Scene | ObsAction::Mute | ObsAction::Source | ObsAction::SetText)
    }

    /// Nom court affiché par défaut sur la touche.
    pub fn default_label(self, target: &str, source: &str) -> String {
        match self {
            ObsAction::Scene => target.to_string(),
            ObsAction::Mute => tr(&format!("Mute {target}"), &format!("Couper {target}")),
            ObsAction::Source => source.to_string(),
            ObsAction::Stream => tr("Stream", "Live"),
            ObsAction::Record => tr("Record", "Enregistrer"),
            ObsAction::RecordPause => tr("Pause rec.", "Pause enreg."),
            ObsAction::VirtualCam => tr("Virtual cam", "Caméra virtuelle"),
            ObsAction::ReplaySave => tr("Save replay", "Sauver replay"),
            ObsAction::SetText => target.to_string(),
        }
    }
}

/// Scènes, entrées et sources d'OBS (pour les listes de l'éditeur).
#[derive(Debug, Clone, Default)]
pub struct ObsCatalog {
    pub version: String,
    pub scenes: Vec<String>,
    pub inputs: Vec<String>,
    pub scene_sources: BTreeMap<String, Vec<String>>,
}

struct Client {
    ws: WebSocket<TcpStream>,
    next_id: u64,
}

fn auth_string(password: &str, salt: &str, challenge: &str) -> String {
    let b64 = base64::engine::general_purpose::STANDARD;
    let secret = b64.encode(Sha256::digest(format!("{password}{salt}").as_bytes()));
    b64.encode(Sha256::digest(format!("{secret}{challenge}").as_bytes()))
}

fn not_reachable(cfg: &ObsConfig) -> anyhow::Error {
    anyhow!(tr(
        &format!(
            "OBS does not answer on {}:{}. Open OBS and turn on Tools → WebSocket Server Settings → Enable WebSocket server.",
            cfg.host, cfg.port
        ),
        &format!(
            "OBS ne répond pas sur {}:{}. Ouvrez OBS et activez Outils → Paramètres du serveur WebSocket → Activer le serveur WebSocket.",
            cfg.host, cfg.port
        ),
    ))
}

impl Client {
    fn connect(cfg: &ObsConfig) -> Result<Self> {
        let addr = (cfg.host.trim(), cfg.port)
            .to_socket_addrs()
            .map_err(|_| not_reachable(cfg))?
            .next()
            .ok_or_else(|| not_reachable(cfg))?;
        let stream = TcpStream::connect_timeout(&addr, Duration::from_millis(1500))
            .map_err(|_| not_reachable(cfg))?;
        stream.set_read_timeout(Some(Duration::from_secs(4)))?;
        stream.set_write_timeout(Some(Duration::from_secs(4)))?;
        let url = format!("ws://{}:{}", cfg.host.trim(), cfg.port);
        let (ws, _) = tungstenite::client(url.as_str(), stream).map_err(|_| not_reachable(cfg))?;
        let mut client = Client { ws, next_id: 1 };

        // Hello (op 0) → Identify (op 1) → Identified (op 2).
        let hello = client.read_op(0)?;
        let mut identify = json!({ "rpcVersion": 1, "eventSubscriptions": 0 });
        if let Some(auth) = hello.get("authentication") {
            if cfg.password.is_empty() {
                bail!(tr(
                    "OBS asks for a password: enter it in Settings → OBS.",
                    "OBS demande un mot de passe : saisissez-le dans Réglages → OBS.",
                ));
            }
            let salt = auth["salt"].as_str().unwrap_or_default();
            let challenge = auth["challenge"].as_str().unwrap_or_default();
            identify["authentication"] = json!(auth_string(&cfg.password, salt, challenge));
        }
        client.send(1, identify)?;
        client.read_op(2)?;
        Ok(client)
    }

    fn send(&mut self, op: u8, d: Value) -> Result<()> {
        self.ws.send(Message::text(json!({ "op": op, "d": d }).to_string()))?;
        Ok(())
    }

    /// Lit les messages jusqu'à l'opération attendue ; une fermeture 4009 = mauvais mot de passe.
    fn read_op(&mut self, op: u64) -> Result<Value> {
        loop {
            match self.ws.read() {
                Ok(Message::Text(t)) => {
                    let v: Value = serde_json::from_str(&t)?;
                    if v["op"].as_u64() == Some(op) {
                        return Ok(v["d"].clone());
                    }
                }
                Ok(Message::Close(frame)) => {
                    let code: u16 = frame.as_ref().map(|f| f.code.into()).unwrap_or(0);
                    if code == 4009 {
                        bail!(tr("Wrong OBS password.", "Mot de passe OBS incorrect."));
                    }
                    let reason = frame.map(|f| f.reason.to_string()).unwrap_or_default();
                    bail!(tr(
                        &format!("OBS closed the connection ({code} {reason})."),
                        &format!("OBS a fermé la connexion ({code} {reason})."),
                    ));
                }
                Ok(_) => {}
                Err(tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed) => {
                    bail!(tr("OBS closed the connection.", "OBS a fermé la connexion."))
                }
                Err(tungstenite::Error::Io(e))
                    if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) =>
                {
                    bail!(tr("OBS takes too long to answer.", "OBS met trop de temps à répondre."))
                }
                Err(e) => return Err(e.into()),
            }
        }
    }

    /// Requête (op 6) et sa réponse (op 7) ; renvoie `responseData`.
    fn request(&mut self, kind: &str, data: Value) -> Result<Value> {
        let id = self.next_id.to_string();
        self.next_id += 1;
        self.send(6, json!({ "requestType": kind, "requestId": id, "requestData": data }))?;
        loop {
            let d = self.read_op(7)?;
            if d["requestId"].as_str() != Some(id.as_str()) {
                continue;
            }
            let status = &d["requestStatus"];
            if status["result"].as_bool() != Some(true) {
                let comment = status["comment"].as_str().unwrap_or("").to_string();
                bail!(tr(
                    &format!("OBS refused « {kind} »: {comment}"),
                    &format!("OBS a refusé « {kind} » : {comment}"),
                ));
            }
            return Ok(d.get("responseData").cloned().unwrap_or(Value::Null));
        }
    }

    fn close(mut self) {
        let _ = self.ws.close(None);
        let _ = self.ws.flush();
    }
}

fn names(v: &Value, list: &str, field: &str) -> Vec<String> {
    v[list]
        .as_array()
        .map(|a| a.iter().filter_map(|i| i[field].as_str().map(str::to_string)).collect())
        .unwrap_or_default()
}

/// Version d'OBS, scènes, entrées et sources de chaque scène.
pub fn fetch_catalog(cfg: &ObsConfig) -> Result<ObsCatalog> {
    let mut c = Client::connect(cfg)?;
    let version = c.request("GetVersion", json!({}))?["obsVersion"].as_str().unwrap_or("").to_string();
    let mut scenes = names(&c.request("GetSceneList", json!({}))?, "scenes", "sceneName");
    // OBS liste les scènes de bas en haut.
    scenes.reverse();
    let inputs = names(&c.request("GetInputList", json!({}))?, "inputs", "inputName");
    let mut scene_sources = BTreeMap::new();
    for s in &scenes {
        let items = c.request("GetSceneItemList", json!({ "sceneName": s }))?;
        scene_sources.insert(s.clone(), names(&items, "sceneItems", "sourceName"));
    }
    c.close();
    Ok(ObsCatalog { version, scenes, inputs, scene_sources })
}

/// État d'OBS affiché sur les touches : scène en cours, entrées coupées, live, enregistrement.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ObsState {
    pub scene: String,
    /// Entrées audio demandées → coupée ou non (absente si OBS ne la connaît pas).
    pub muted: BTreeMap<String, bool>,
    pub streaming: bool,
    pub recording: bool,
    pub record_paused: bool,
    pub virtualcam: bool,
}

/// Lit l'état d'OBS (une connexion, quelques requêtes). `inputs` : entrées dont on veut savoir
/// si elles sont coupées. Une requête refusée (caméra virtuelle absente…) laisse sa valeur à faux.
pub fn query_state(cfg: &ObsConfig, inputs: &[String]) -> Result<ObsState> {
    let mut c = Client::connect(cfg)?;
    let mut st = ObsState::default();
    let active = |v: &Value| v["outputActive"].as_bool().unwrap_or(false);
    if let Ok(r) = c.request("GetCurrentProgramScene", json!({})) {
        st.scene = r["currentProgramSceneName"]
            .as_str()
            .or_else(|| r["sceneName"].as_str())
            .unwrap_or("")
            .to_string();
    }
    for name in inputs {
        if let Ok(r) = c.request("GetInputMute", json!({ "inputName": name })) {
            st.muted.insert(name.clone(), r["inputMuted"].as_bool().unwrap_or(false));
        }
    }
    if let Ok(r) = c.request("GetStreamStatus", json!({})) {
        st.streaming = active(&r);
    }
    if let Ok(r) = c.request("GetRecordStatus", json!({})) {
        st.recording = active(&r);
        st.record_paused = r["outputPaused"].as_bool().unwrap_or(false);
    }
    if let Ok(r) = c.request("GetVirtualCamStatus", json!({})) {
        st.virtualcam = active(&r);
    }
    c.close();
    Ok(st)
}

/// Exécute l'action d'une touche ; renvoie un court message pour la barre d'état.
pub fn run_action(cfg: &ObsConfig, action: ObsAction, target: &str, source: &str) -> Result<String> {
    if action.needs_target() && target.trim().is_empty() {
        bail!(tr("Choose a scene or an input for this OBS key.", "Choisissez une scène ou une entrée pour cette touche OBS."));
    }
    let mut c = Client::connect(cfg)?;
    let on_off = |v: &Value, key: &str| v[key].as_bool().unwrap_or(false);
    let msg = match action {
        ObsAction::Scene => {
            c.request("SetCurrentProgramScene", json!({ "sceneName": target }))?;
            tr(&format!("OBS: scene « {target} »"), &format!("OBS : scène « {target} »"))
        }
        ObsAction::Mute => {
            let r = c.request("ToggleInputMute", json!({ "inputName": target }))?;
            if on_off(&r, "inputMuted") {
                tr(&format!("OBS: « {target} » muted"), &format!("OBS : « {target} » coupé"))
            } else {
                tr(&format!("OBS: « {target} » on"), &format!("OBS : « {target} » rétabli"))
            }
        }
        ObsAction::Source => {
            if source.trim().is_empty() {
                bail!(tr("Choose the source to show or hide.", "Choisissez la source à afficher ou masquer."));
            }
            let id = c.request("GetSceneItemId", json!({ "sceneName": target, "sourceName": source }))?["sceneItemId"].clone();
            let shown = on_off(
                &c.request("GetSceneItemEnabled", json!({ "sceneName": target, "sceneItemId": id }))?,
                "sceneItemEnabled",
            );
            c.request(
                "SetSceneItemEnabled",
                json!({ "sceneName": target, "sceneItemId": id, "sceneItemEnabled": !shown }),
            )?;
            if shown {
                tr(&format!("OBS: « {source} » hidden"), &format!("OBS : « {source} » masquée"))
            } else {
                tr(&format!("OBS: « {source} » shown"), &format!("OBS : « {source} » affichée"))
            }
        }
        ObsAction::Stream => {
            let r = c.request("ToggleStream", json!({}))?;
            if on_off(&r, "outputActive") { tr("OBS: live started", "OBS : live lancé") } else { tr("OBS: live stopped", "OBS : live arrêté") }
        }
        ObsAction::Record => {
            let r = c.request("ToggleRecord", json!({}))?;
            if on_off(&r, "outputActive") {
                tr("OBS: recording", "OBS : enregistrement lancé")
            } else {
                tr("OBS: recording stopped", "OBS : enregistrement arrêté")
            }
        }
        ObsAction::RecordPause => {
            c.request("ToggleRecordPause", json!({}))?;
            tr("OBS: recording paused / resumed", "OBS : enregistrement en pause / repris")
        }
        ObsAction::VirtualCam => {
            let r = c.request("ToggleVirtualCam", json!({}))?;
            if on_off(&r, "outputActive") { tr("OBS: virtual camera on", "OBS : caméra virtuelle activée") } else { tr("OBS: virtual camera off", "OBS : caméra virtuelle coupée") }
        }
        ObsAction::ReplaySave => {
            c.request("SaveReplayBuffer", json!({}))?;
            tr("OBS: replay saved", "OBS : replay enregistré")
        }
        ObsAction::SetText => {
            // Sources Texte (GDI+ sous Windows, FreeType 2) : le réglage s'appelle « text ».
            c.request(
                "SetInputSettings",
                json!({ "inputName": target, "inputSettings": { "text": source } }),
            )?;
            tr(&format!("OBS: text of « {target} » changed"), &format!("OBS : texte de « {target} » changé"))
        }
    };
    c.close();
    Ok(msg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    /// Faux OBS : vérifie l'authentification et répond aux requêtes, en notant leur type.
    fn fake_obs(password: &'static str) -> (u16, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        std::thread::spawn(move || {
            let mut muted = false;
            let mut shown = true;
            for stream in listener.incoming() {
                let Ok(stream) = stream else { continue };
                let mut ws = tungstenite::accept(stream).unwrap();
                ws.send(Message::text(
                    json!({"op":0,"d":{"obsWebSocketVersion":"5.5.0","rpcVersion":1,
                        "authentication":{"challenge":"chal","salt":"salt"}}})
                    .to_string(),
                ))
                .unwrap();
                let id: Value = serde_json::from_str(&ws.read().unwrap().into_text().unwrap()).unwrap();
                if id["d"]["authentication"].as_str() != Some(auth_string(password, "salt", "chal").as_str()) {
                    let _ = ws.close(Some(tungstenite::protocol::CloseFrame {
                        code: 4009.into(),
                        reason: "Authentication failed.".into(),
                    }));
                    let _ = ws.flush();
                    continue;
                }
                ws.send(Message::text(json!({"op":2,"d":{"negotiatedRpcVersion":1}}).to_string())).unwrap();
                while let Ok(Message::Text(t)) = ws.read() {
                    let v: Value = serde_json::from_str(&t).unwrap();
                    let kind = v["d"]["requestType"].as_str().unwrap().to_string();
                    log.lock().unwrap().push(kind.clone());
                    let (ok, data) = match kind.as_str() {
                        "GetVersion" => (true, json!({"obsVersion":"31.0.0"})),
                        "GetSceneList" => (true, json!({"scenes":[{"sceneName":"Fin"},{"sceneName":"Jeu"}]})),
                        "GetInputList" => (true, json!({"inputs":[{"inputName":"Micro"}]})),
                        "GetSceneItemList" => (true, json!({"sceneItems":[{"sourceName":"Webcam"}]})),
                        "SetCurrentProgramScene" => (v["d"]["requestData"]["sceneName"] == "Jeu", json!(null)),
                        "ToggleInputMute" => { muted = !muted; (true, json!({"inputMuted": muted})) }
                        "GetSceneItemId" => (true, json!({"sceneItemId": 7})),
                        "GetSceneItemEnabled" => (true, json!({"sceneItemEnabled": shown})),
                        "SetSceneItemEnabled" => { shown = v["d"]["requestData"]["sceneItemEnabled"].as_bool().unwrap(); (true, json!(null)) }
                        "ToggleRecord" => (true, json!({"outputActive": true})),
                        "SetInputSettings" => (v["d"]["requestData"]["inputSettings"]["text"].is_string(), json!(null)),
                        "GetCurrentProgramScene" => (true, json!({"currentProgramSceneName":"Jeu"})),
                        "GetInputMute" => (v["d"]["requestData"]["inputName"] == "Micro", json!({"inputMuted": muted})),
                        "GetStreamStatus" => (true, json!({"outputActive": false})),
                        "GetRecordStatus" => (true, json!({"outputActive": true, "outputPaused": false})),
                        _ => (false, json!(null)),
                    };
                    let mut d = json!({"requestType": kind, "requestId": v["d"]["requestId"],
                        "requestStatus": {"result": ok, "code": if ok {100} else {600}, "comment": "inconnu"}});
                    if !data.is_null() { d["responseData"] = data; }
                    ws.send(Message::text(json!({"op":7,"d":d}).to_string())).unwrap();
                }
            }
        });
        (port, seen)
    }

    fn cfg(port: u16, password: &str) -> ObsConfig {
        ObsConfig { host: "127.0.0.1".into(), port, password: password.into() }
    }

    #[test]
    fn auth_matches_obs_documentation_formula() {
        // base64(sha256(base64(sha256(password + salt)) + challenge))
        let a = auth_string("pw", "s", "c");
        assert_eq!(a.len(), 44);
        assert_ne!(a, auth_string("pw2", "s", "c"));
    }

    #[test]
    fn catalog_and_actions_against_fake_obs() {
        let (port, seen) = fake_obs("secret");
        let c = cfg(port, "secret");
        let cat = fetch_catalog(&c).unwrap();
        assert_eq!(cat.version, "31.0.0");
        assert_eq!(cat.scenes, vec!["Jeu", "Fin"], "ordre affiché dans OBS");
        assert_eq!(cat.inputs, vec!["Micro"]);
        assert_eq!(cat.scene_sources["Jeu"], vec!["Webcam"]);

        assert!(run_action(&c, ObsAction::Scene, "Jeu", "").is_ok());
        assert!(run_action(&c, ObsAction::Scene, "Inconnue", "").is_err());
        assert!(run_action(&c, ObsAction::Mute, "Micro", "").unwrap().contains("Micro"));
        run_action(&c, ObsAction::Source, "Jeu", "Webcam").unwrap();
        assert!(seen.lock().unwrap().contains(&"SetSceneItemEnabled".to_string()));
        run_action(&c, ObsAction::Record, "", "").unwrap();
        run_action(&c, ObsAction::SetText, "Message", "Je reviens !").unwrap();
        let st = query_state(&c, &["Micro".to_string(), "Absente".to_string()]).unwrap();
        assert_eq!(st.scene, "Jeu");
        assert_eq!(st.muted.get("Micro"), Some(&true), "coupée par ToggleInputMute plus haut");
        assert!(!st.muted.contains_key("Absente"));
        assert!(st.recording && !st.streaming && !st.virtualcam);
        // Une action non gérée par OBS remonte son refus.
        assert!(run_action(&c, ObsAction::ReplaySave, "", "").is_err());
    }

    #[test]
    fn wrong_password_is_explained() {
        let (port, _) = fake_obs("secret");
        let e = fetch_catalog(&cfg(port, "nope")).unwrap_err().to_string();
        assert!(e.contains("password") || e.contains("passe"), "{e}");
        let e = fetch_catalog(&cfg(port, "")).unwrap_err().to_string();
        assert!(e.contains("password") || e.contains("passe"), "{e}");
    }

    #[test]
    fn obs_not_running_is_explained() {
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let e = run_action(&cfg(port, ""), ObsAction::Record, "", "").unwrap_err().to_string();
        assert!(e.contains("WebSocket"), "{e}");
    }
}
