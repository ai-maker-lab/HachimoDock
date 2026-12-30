//! Volatile voice of the device's currently displayed pet. No persona text,
//! credentials or per-pet gain is accepted or persisted by this bridge.
use serde::{Deserialize,Serialize};
use std::sync::{Mutex,OnceLock};
use std::time::{Duration, Instant};

use crate::lan_agent::widget_data::Route;

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum VoiceRoute {
    Usb(String),
    Wifi(String),
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PetVoice {
    board_device_id: String,
    appearance_id: String,
    #[serde(default, skip_serializing)]
    route: Option<VoiceRoute>,
    speaker: String,
    clone_speaker_id: String,
    speed: f32,
    #[serde(default, skip_serializing_if = "crate::persona_tts::VoiceOverrides::is_empty")]
    tts_overrides: crate::persona_tts::VoiceOverrides,
}
impl PetVoice {
    fn matches(&self, target: &Route) -> bool {
        match (target, &self.route) {
            (Route::Wifi { board, boot }, Some(VoiceRoute::Wifi(origin))) =>
                board == &self.board_device_id && boot == origin,
            (Route::Usb { board, connection }, Some(VoiceRoute::Usb(origin))) =>
                board == &self.board_device_id && origin.parse::<u64>() == Ok(*connection),
            (Route::Usb { board, .. }, None) => board == &self.board_device_id,
            _ => false,
        }
    }

    fn validate(&self) -> Result<(), String> {
        let identifier = |s: &str, max: usize| !s.is_empty() && s.len() <= max
            && s.bytes().all(|c| c.is_ascii_alphanumeric() || b"_-.".contains(&c));
        if !identifier(&self.board_device_id, 128) || !identifier(&self.appearance_id, 128)
            || !identifier(&self.speaker, 128)
            || !self.clone_speaker_id.is_empty() && !identifier(&self.clone_speaker_id, 128)
            || !self.speed.is_finite() || !(0.5..=2.0).contains(&self.speed)
        {
            return Err("宠物朗读音色配置无效".into());
        }
        let valid_route = match &self.route {
            Some(VoiceRoute::Usb(id)) => id.parse::<u64>().is_ok_and(|n| n != 0 && n.to_string() == *id),
            Some(VoiceRoute::Wifi(boot)) => boot.len() == 16 && boot.bytes().all(|v| v.is_ascii_hexdigit()),
            None => true,
        };
        if !valid_route { return Err("宠物音色连接标识无效".into()); }
        self.tts_overrides.validate()
    }
}
#[derive(Default)]
struct Current(Option<(PetVoice, Instant)>);
impl Current {
    fn voice(&self, board: &str, now: Instant) -> Option<PetVoice> {
        self.0.as_ref().filter(|(v, at)| v.board_device_id == board
            && now.saturating_duration_since(*at) < Duration::from_secs(30)).map(|(v, _)| v.clone())
    }
}
static CURRENT: Mutex<Current> = Mutex::new(Current(None));
static PREVIOUS:Mutex<Option<PetVoice>>=Mutex::new(None);
static PREPARATION_FILE:OnceLock<std::path::PathBuf>=OnceLock::new();
pub(crate) fn configure_preparation(path:std::path::PathBuf){
    if PREPARATION_FILE.set(path.clone()).is_err(){return;}
    use std::io::Read;
    const MAX_VOICE_BYTES: u64 = 32 * 1024;
    let Ok(file) = std::fs::File::open(path) else { return; };
    let mut bytes = Vec::new();
    if file.take(MAX_VOICE_BYTES + 1).read_to_end(&mut bytes).is_err() || bytes.len() as u64 > MAX_VOICE_BYTES { return; }
    if let Ok(voice) = serde_json::from_slice::<PetVoice>(&bytes) {
        if voice.validate().is_ok() { *PREVIOUS.lock().unwrap() = Some(voice); }
    }
}
/// Last known voice can prepare disk audio before USB connects; it can NEVER
/// authorize playback. Playback still requires the live CURRENT heartbeat.
pub(crate) fn preparation_config(board:&str)->Result<crate::doubao_tts::DoubaoTtsConfig,String>{
    if !board.is_empty(){return config(board);}
    let voice=PREVIOUS.lock().map_err(|_|"音色缓存不可用")?.clone().ok_or("等待首次选择宠物音色")?;
    voice.tts_overrides.config(&voice.speaker, &voice.clone_speaker_id, voice.speed)
}

#[tauri::command]
pub fn component_speech_set_pet_voice(input: Option<PetVoice>) -> Result<(), String> {
    if let Some(v) = &input { v.validate()?; }
    if let Some(mut saved) = input.clone() {
        saved.route = None;
        let v = &saved;
        let mut previous=PREVIOUS.lock().map_err(|_|"音色缓存不可用")?;
        if previous.as_ref()!=Some(v){
            if let Some(path)=PREPARATION_FILE.get(){
                use std::io::Write;
                let _=(||->std::io::Result<()>{let parent=path.parent().unwrap();std::fs::create_dir_all(parent)?;let mut f=tempfile::NamedTempFile::new_in(parent)?;serde_json::to_writer(&mut f,v)?;f.flush()?;f.as_file().sync_all()?;f.persist(path).map_err(|e|e.error)?;Ok(())})();
            }
            *previous=Some(v.clone());
        }
    }
    CURRENT.lock().map_err(|_| "宠物音色暂不可用")?.0 = input.map(|v| (v, Instant::now()));
    Ok(())
}
// Refresh only on an active device view that uses speech. The editor can
// supply instant updates, but playback doesn't rely on its timers surviving.
pub(crate) fn refresh_if_due(
    app:&tauri::AppHandle, usb:&crate::usb_serial::UsbSerialManager,
    target:crate::lan_agent::component_events::EventTarget,
) {
    static LAST: Mutex<Option<(Route,Instant)>>=Mutex::new(None);
    let now=Instant::now();
    let Ok(current)=CURRENT.lock() else{return;};
    if current.0.as_ref().is_some_and(|(voice,at)|
        voice.matches(&target.route) && now.saturating_duration_since(*at)<Duration::from_secs(18))
    {return;}
    let baseline=current.0.as_ref().map(|(_,at)|*at);
    drop(current);
    {
        let Ok(mut last)=LAST.lock() else{return;};
        if last.as_ref().is_some_and(|(route,at)|*route==target.route &&
            now.saturating_duration_since(*at)<Duration::from_secs(5)){return;}
        *last=Some((target.route.clone(),now));
    }
    if usb.transfer_in_progress() || crate::component_audio::voice_busy(){return;}
    let app=app.clone();
    let usb=usb.clone();
    tauri::async_runtime::spawn(async move {
        if !target.local(&usb){return;}
        let Ok(profile)=crate::realtime_chat::hardware::resolve(&app,&target.route).await else{return;};
        // A late observation cannot override a more recent edit, route or
        // disconnect. Only the route-scoped TTS subset enters this cache.
        if !target.local(&usb) || now.elapsed()>=Duration::from_secs(15){return;}
        let voice=PetVoice{
            board_device_id:profile.board_device_id,
            appearance_id:profile.appearance_id,
            route:Some(match &target.route {
                Route::Usb{connection,..}=>VoiceRoute::Usb(connection.to_string()),
                Route::Wifi{boot,..}=>VoiceRoute::Wifi(boot.clone()),
            }),
            speaker:profile.voice.speaker,clone_speaker_id:profile.voice.clone_speaker_id,
            speed:profile.voice.speed,tts_overrides:profile.voice.tts_overrides,
        };
        if voice.validate().is_err() || !voice.matches(&target.route){return;}
        if let Ok(mut current)=CURRENT.lock(){
            if current.0.as_ref().map(|(_,at)|*at)==baseline {current.0=Some((voice,now));}
        }
    });
}

pub(crate) fn ready_for(board: &str, target: Option<&Route>) -> bool {
    CURRENT.lock().ok().and_then(|v| v.voice(board, Instant::now()))
        .is_some_and(|voice| target.map_or(voice.route.is_none(), |target| voice.matches(target)))
}

#[cfg(test)]
pub fn ready(board: &str) -> bool {
    CURRENT.lock().ok().and_then(|v| v.voice(board, Instant::now())).is_some()
}
pub fn config(board: &str) -> Result<crate::doubao_tts::DoubaoTtsConfig, String> {
    config_for(board, None)
}

pub(crate) fn config_for(board: &str, target: Option<&Route>) -> Result<crate::doubao_tts::DoubaoTtsConfig, String> {
    let voice = CURRENT.lock().map_err(|_| "宠物音色暂不可用")?
        .voice(board, Instant::now()).filter(|voice| target.is_none_or(|t|voice.matches(t)))
        .ok_or("正在等待当前宠物音色，请保持客户端运行")?;
    voice.tts_overrides.config(&voice.speaker, &voice.clone_speaker_id, voice.speed)
}

#[cfg(test)]
pub(crate) fn acceptance_persona(root:&std::path::Path,id:&str)->serde_json::Value{
    let path=root.join("custom-appearances").join(id).join("persona-voice.json");
    match std::fs::read(path){
        Ok(raw)=>serde_json::from_slice(&raw).expect("saved voice must be valid"),
        Err(e) if e.kind()==std::io::ErrorKind::NotFound&&id=="builtin-terrier"=>{
            // Same factory fallback used by the frontend when no override exists.
            crate::realtime_chat::native_persona::defaults()["terrier"].clone()
        },
        Err(e)=>panic!("cannot read selected pet voice: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pet() -> PetVoice { PetVoice { board_device_id:"board-a".into(), route:None, appearance_id:"terrier".into(),
        speaker:"zh_female_vv_uranus_bigtts".into(), clone_speaker_id:String::new(), speed:1.15, tts_overrides: Default::default() } }
    #[test]
    fn voice_heartbeat_is_scoped_to_transport_and_generation() {
        let mut v = pet();
        let route = |boot: &str| Route::Wifi { board: v.board_device_id.clone(), boot: boot.into() };
        let a = route("0000000000000001");
        let b = route("0000000000000002");
        let usb = Route::Usb { board: v.board_device_id.clone(), connection: 7 };
        assert!(v.matches(&usb));
        assert!(!v.matches(&a));
        v.route = Some(VoiceRoute::Wifi("0000000000000001".into()));
        assert!(v.validate().is_ok() && v.matches(&a));
        assert!(!v.matches(&b) && !v.matches(&usb));
        assert!(serde_json::to_value(&v).unwrap().get("route").is_none());
        v.route = Some(VoiceRoute::Usb("7".into()));
        assert!(v.validate().is_ok() && v.matches(&usb));
        assert!(!v.matches(&Route::Usb { board: v.board_device_id.clone(), connection: 8 }));
    }
    #[test]
    fn current_pet_follows_switch_and_rejects_stale_or_other_board() {
        let now = Instant::now();
        let mut current = Current(Some((pet(), now)));
        assert_eq!(current.voice("board-a", now).unwrap(), pet());
        assert!(current.voice("board-b", now).is_none());
        assert!(current.voice("board-a", now + Duration::from_secs(30)).is_none());
        let mut next = pet(); next.appearance_id="nessie".into(); next.clone_speaker_id="S_test".into();
        current.0=Some((next.clone(), now));
        assert_eq!(current.voice("board-a", now).unwrap(), next);
        let cfg=crate::doubao_tts::DoubaoTtsConfig::new("test", &next.speaker, &next.clone_speaker_id, next.speed, "");
        assert_eq!(cfg.speaker, "S_test"); assert_eq!(cfg.speed, 1.15);
        current.0=None; assert!(current.voice("board-a", now).is_none());
    }
    #[test]
    fn bridge_only_accepts_bounded_voice_fields() {
        assert!(pet().validate().is_ok());
        for speed in [0.0, f32::NAN, 2.1] { let mut v=pet();v.speed=speed;assert!(v.validate().is_err()); }
        let mut v=pet();v.speaker="x".repeat(129);assert!(v.validate().is_err());
        v=pet();v.appearance_id="../other".into();assert!(v.validate().is_err());
        let raw=r#"{"boardDeviceId":"board-a","appearanceId":"pet","speaker":"s","cloneSpeakerId":"","speed":1,"volume":0.3}"#;
        assert!(serde_json::from_str::<PetVoice>(raw).is_err());
    }
}
