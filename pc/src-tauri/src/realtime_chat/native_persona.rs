//! Resolve only local, confirmed appearance identities. Stored voice overrides
//! cannot select a network service or supply credentials.
use super::{RealtimeChatStartInput, VoiceSpec};
use serde_json::Value;
use std::{fs, io::Read, path::Path, sync::OnceLock};
use tauri::Manager;

const UNCONFIGURED: &str = "当前形象还没有设置人设与声音，请先在画廊中设置。";
const INVALID: &str = "当前形象资料无法读取，请重新保存人设与声音。";

pub(crate) fn defaults() -> &'static Value {
    static DEFAULTS: OnceLock<Value> = OnceLock::new();
    DEFAULTS.get_or_init(|| {
        serde_json::from_str(include_str!("../../../src/lib/persona-defaults.json"))
            .expect("bundled persona defaults")
    })
}

fn read(path: &Path, limit: u64) -> Result<Option<Value>, String> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Ok(meta) if meta.is_file() && meta.len() <= limit => (),
        _ => return Err(INVALID.into()),
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .map_err(|_| INVALID)?
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| INVALID)?;
    if bytes.len() as u64 > limit {
        return Err(INVALID.into());
    }
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|_| INVALID.into())
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default().trim()
}

pub(crate) fn load(
    app: &tauri::AppHandle,
    board: &str,
    id: &str,
) -> Result<RealtimeChatStartInput, String> {
    let root = app.path().app_local_data_dir().map_err(|_| INVALID)?;
    load_from(&root, board, id)
}

fn load_from(root: &Path, board: &str, id: &str) -> Result<RealtimeChatStartInput, String> {
    if crate::validate_appearance_id(id)? != id
        || id.len() > 128
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
    {
        return Err(INVALID.into());
    }
    let dir = root.join("custom-appearances").join(id);
    let builtin = id == "builtin-terrier";
    for folder in [dir.parent().ok_or(INVALID)?, dir.as_path()] {
        match fs::symlink_metadata(folder) {
            Ok(m) if m.is_dir() => (),
            Err(e) if builtin && e.kind() == std::io::ErrorKind::NotFound => (),
            _ => return Err(INVALID.into()),
        }
    }
    let manifest = if builtin {
        Value::Null
    } else {
        read(&dir.join("manifest.json"), 4 * 1024 * 1024)?
            .filter(|v| v["id"] == id)
            .ok_or(INVALID)?
    };
    let saved = read(&dir.join("persona-voice.json"), 128 * 1024)?;
    let raw = match saved {
        None if builtin => &defaults()["terrier"],
        None => return Err(UNCONFIGURED.into()),
        Some(ref v) if v.is_object() => v,
        _ => return Err(INVALID.into()),
    };
    let p = &raw["persona"];
    let v = &raw["voice"];
    let name = text(&p["display_name"]);
    let style = text(&p["style"]);
    let speaker = text(&v["speaker"]);
    if name.is_empty() || style.is_empty() || speaker.is_empty() {
        return Err(UNCONFIGURED.into());
    }
    let factory = &defaults()["terrier"];
    let template = if builtin {
        &factory["persona"]
    } else {
        &defaults()["templates"][0]
    };
    let field = |key: &str| {
        p[key]
            .as_str()
            .unwrap_or_else(|| text(&template[key]))
            .trim()
            .to_owned()
    };
    let mut intro = field("intro");
    let mut greeting = field("greeting");
    if !builtin {
        let old = text(&manifest["name"]);
        if !p["intro"].is_string() {
            intro = text(&manifest["description"]).to_string();
        }
        if (!p["intro"].is_string() && intro.is_empty())
            || intro == format!("{old}，一个住在你桌上的小伙伴。")
        {
            intro = format!("{name}，一个住在你桌上的小伙伴。");
        }
        if !p["greeting"].is_string() || greeting == format!("嗨，我是{old}，今天想聊点什么？")
        {
            greeting = format!("嗨，我是{name}，今天想聊点什么？");
        }
    }
    let mut lines = vec![
        format!("你是「{name}」。{intro}"),
        format!("性格与说话风格：{style}"),
    ];
    for (key, label) in [("address", "称呼"), ("forbidden", "禁止")] {
        let value = field(key);
        if !value.is_empty() {
            lines.push(format!("{label}：{value}。"));
        }
    }
    let language = match text(&p["language"]).to_ascii_lowercase().as_str() {
        "en" => "en",
        "auto" => "auto",
        _ => "zh",
    };
    lines.push(text(&defaults()["language"][language]).to_string());
    lines.push(text(&defaults()["rules"]).to_string());
    let catalog = crate::doubao_tts::voice_catalog();
    let follow = v["follow_local"] == true;
    let legacy = catalog["legacySpeakerIds"]
        .as_array()
        .is_some_and(|ids| ids.iter().any(|s| s == speaker));
    let speed = v["speed"]
        .as_f64()
        .or_else(|| text(&v["speed"]).parse::<f64>().ok())
        .filter(|s| s.is_finite())
        .unwrap_or(if builtin { 1.05 } else { 1.0 });
    let voice = VoiceSpec {
        speaker: if follow || legacy {
            text(&catalog["defaultSpeaker"])
        } else {
            speaker
        }
        .to_string(),
        clone_speaker_id: if follow {
            String::new()
        } else {
            text(&v["clone_speaker_id"]).to_string()
        },
        speed: speed.clamp(0.5, 2.0) as f32,
        volume: crate::voice_chat_settings::DEFAULT_REALTIME_VOLUME,
        tts_overrides: if follow || v["tts_overrides"].is_null() {
            Default::default()
        } else {
            serde_json::from_value(v["tts_overrides"].clone()).map_err(|_| INVALID)?
        },
    };
    voice.tts_overrides.validate()?;
    Ok(RealtimeChatStartInput {
        board_device_id: board.to_string(),
        appearance_id: id.to_string(),
        display_name: name.to_string(),
        system_prompt: lines.join("\n"),
        greeting,
        voice,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn only_factory_defaults_without_a_local_profile() {
        let d = tempfile::tempdir().unwrap();
        let user = d.path().join("custom-appearances/pet");
        fs::create_dir_all(&user).unwrap();
        fs::write(user.join("manifest.json"), r#"{"id":"pet","name":"old"}"#).unwrap();
        let pet = load_from(d.path(), "board", "builtin-terrier").unwrap();
        assert_eq!(pet.voice.speaker, "zh_female_peiqi_uranus_bigtts");
        assert_eq!(pet.display_name, "小西");
        assert_eq!(pet.voice.speed, 1.05);
        assert!(pet.system_prompt.ends_with(text(&defaults()["rules"])));
        assert_eq!(
            load_from(d.path(), "board", "pet").unwrap_err(),
            UNCONFIGURED
        );
        for id in ["", "../pet", "pet/../pet", "..", "x:y", "pet\\bad", " pet"] {
            assert!(load_from(d.path(), "board", id).is_err());
        }
        let path = user.join("persona-voice.json");
        fs::write(&path, "{").unwrap();
        assert!(load_from(d.path(), "board", "pet").is_err());
        fs::write(
            &path,
            r#"{"persona":{"display_name":"X"},"voice":{"speaker":"s"}}"#,
        )
        .unwrap();
        assert_eq!(
            load_from(d.path(), "board", "pet").unwrap_err(),
            UNCONFIGURED
        );
        let mut saved = json!({"persona":{"display_name":"new","style":"short","language":"en","address":"","forbidden":""},
            "voice":{"speaker":"s","clone_speaker_id":"clone","speed":3,"tts_overrides":{"mimo":{"model":"m","voice":"v"}}}});
        fs::write(&path, saved.to_string()).unwrap();
        let custom = load_from(d.path(), "board", "pet").unwrap();
        assert_eq!(custom.voice.clone_speaker_id, "clone");
        assert_eq!(custom.voice.speed, 2.0);
        assert!(!custom.voice.tts_overrides.is_empty());
        assert!(custom.system_prompt.contains("Always answer in English."));
        assert!(!custom.system_prompt.contains("称呼："));
        assert!(custom.greeting.contains("new"));
        saved["voice"]["follow_local"] = true.into();
        saved["persona"]["display_name"] = "edited".into();
        fs::write(&path, saved.to_string()).unwrap();
        let fresh = load_from(d.path(), "board", "pet").unwrap();
        assert_eq!(fresh.display_name, "edited");
        assert_eq!(fresh.voice.speaker, "zh_female_vv_uranus_bigtts");
        assert!(fresh.voice.clone_speaker_id.is_empty() && fresh.voice.tts_overrides.is_empty());
    }
}
