//! User-approved, process-local numeric links. No reads of other components'
//! files, no implicit provider activation, no persistent samples or grants.
use super::*;
use crate::component_library::link_receipt;
use std::time::Instant;

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Export {
    unit: String,
    ttl_sec: u32,
}

fn valid_unit(unit: &str) -> bool {
    matches!(
        unit,
        "count" | "percent" | "ms" | "s" | "min" | "steps" | "centi-celsius" | "bytes" | "points"
    )
}

pub(super) fn validate(p: &Plan, r: &Value, v2: bool) -> Result<(), String> {
    let invalid = || "共享需组合 v2/v3、可公开的整数绑定与明确的来源、单位、有效期".to_string();
    if p.exports.len() > 8 || !v2 && !p.exports.is_empty() {
        return Err(invalid());
    }
    for (field, export) in &p.exports {
        let b = p.bindings.get(field).ok_or_else(invalid)?;
        if !valid_unit(&export.unit)
            || !(1..=3600).contains(&export.ttl_sec)
            || r["vars"][field]["type"] != "int"
            || !matches!(
                p.sources.get(&b.source),
                Some(
                    Source::Counter { .. }
                        | Source::Timer { .. }
                        | Source::Ledger { .. }
                        | Source::Clock {}
                )
            )
        {
            return Err(invalid());
        }
    }
    for (alias, source) in &p.sources {
        if let Source::SharedField {
            component,
            field,
            unit,
        } = source
        {
            if !v2
                || !p.exports.is_empty()
                || !p.async_workflows.is_empty()
                || !p.workflows.is_empty()
                || !crate::component_extension::valid_id(component)
                || !name(field, 31)
                || !valid_unit(unit)
                || !p.bindings.values().any(|b| b.source == *alias)
            {
                return Err(invalid());
            }
            for (key, b) in p.bindings.iter().filter(|(_, b)| b.source == *alias) {
                let ty = match b.pointer.as_str() {
                    "/value" | "/age_ms" => "int",
                    "/state" | "/unit" | "/observed_at" => "string",
                    _ => return Err(invalid()),
                };
                if r["vars"][key]["type"] != ty {
                    return Err(invalid());
                }
            }
        }
    }
    Ok(())
}

struct Sample {
    value: i64,
    observed_at: i64,
    at: Instant,
}
struct Grant {
    home: PathBuf,
    sender: [u8; 32],
    receiver: [u8; 32],
    source: String,
    source_hash: String,
    field: String,
    unit: String,
    ttl_sec: u32,
    target_hash: String,
    sample: Option<Sample>,
}
type Links = BTreeMap<(String, String), Grant>;
fn links() -> &'static Mutex<Links> {
    static DATA: OnceLock<Mutex<Links>> = OnceLock::new();
    DATA.get_or_init(Default::default)
}
pub(super) fn forget(id: &str) {
    if let Ok(mut active) = links().lock() {
        active.retain(|(target, _), g| target != id && g.source != id);
    }
}

// The UI first resolves an offer. It confirms the exact source revision in
// a second call. Both endpoints are resolved again before taking the record
// mutex, preserving library -> record lock ordering.
pub(crate) fn desktop(home: &Path, root: &Path, id: &str, input: &Value) -> Result<Value, String> {
    let _scope = resolution_scope();
    let (target_hash, target, _) = crate::component_library::latest_application(home, id)?;
    if input["versionHash"] != target_hash || !is_engine(&target.engine) {
        return Err("请刷新组件后重新选择共享字段".into());
    }
    let target_plan = plan(&target)?;
    let alias = input["alias"].as_str().ok_or("缺少字段别名")?;
    if input["operation"] == "field-link-revoke" {
        let _guard = record_transaction().lock().map_err(|_| "共享暂不可用")?;
        ensure_library_revision()?;
        let mut active = links().lock().map_err(|_| "共享暂不可用")?;
        active.remove(&(id.into(), alias.into()));
        return Ok(json!({"revoked":true}));
    }
    let Some(Source::SharedField {
        component,
        field,
        unit,
    }) = target_plan.sources.get(alias)
    else {
        return Err("未声明共享字段".into());
    };
    if component == id {
        return Err("不能向自身订阅".into());
    }
    let (source_hash, source, _) = crate::component_library::latest_application(home, component)?;
    if !is_engine(&source.engine) {
        return Err("来源未提供组合数据".into());
    }
    let producer = plan(&source)?;
    let offer = producer
        .exports
        .get(field)
        .filter(|x| x.unit == *unit)
        .ok_or("来源未声明相同字段和单位")?;
    let _guard = record_transaction().lock().map_err(|_| "共享暂不可用")?;
    ensure_library_revision()?;
    if !crate::component_service_settings::enabled(&root.join(id))?
        || !crate::component_service_settings::enabled(&root.join(component))?
    {
        return Err("请先启用双方的组件服务".into());
    }
    let missing = "共享双方需要重新导入并核对当前版本";
    let sender = link_receipt(home, component, &source_hash).ok_or(missing)?;
    let receiver = link_receipt(home, id, &target_hash).ok_or(missing)?;
    if input["operation"] == "field-link-offer" {
        return Ok(
            json!({"sourceHash":source_hash,"component":component,"field":field,"unit":unit,"ttlSec":offer.ttl_sec}),
        );
    }
    if input["operation"] != "field-link-grant" || input["sourceHash"] != source_hash {
        return Err("来源版本已变化，请重新核对".into());
    }
    let mut active = links().lock().map_err(|_| "共享暂不可用")?;
    if active.len() >= 64 {
        return Err("本次会话的共享字段已满，请先撤销旧授权".into());
    }
    active.insert(
        (id.into(), alias.into()),
        Grant {
            home: home.into(),
            sender,
            receiver,
            source: component.clone(),
            field: field.clone(),
            unit: unit.clone(),
            ttl_sec: offer.ttl_sec,
            target_hash,
            source_hash,
            sample: None,
        },
    );
    Ok(json!({"granted":true}))
}

fn projection(g: Option<&Grant>, now: Instant) -> (Value, &'static str) {
    let Some(g) = g else {
        return (json!({"state":"locked"}), "locked");
    };
    let Some(s) = g.sample.as_ref() else {
        return (json!({"state":"offline","unit":g.unit}), "offline");
    };
    let age = now.saturating_duration_since(s.at);
    let state = if age.as_secs() >= u64::from(g.ttl_sec) {
        "stale"
    } else {
        "ready"
    };
    let mut result = json!({"unit":g.unit,"state":state,"observed_at":s.observed_at.to_string(),
                           "age_ms":age.as_millis().min(1_000_000_000) as u64});
    if state == "ready" {
        result["value"] = s.value.into();
    }
    (result, state)
}

pub(super) fn read(id: &str, hash: Option<&str>, alias: &str) -> (Value, &'static str) {
    let locked = || projection(None, Instant::now());
    let Some(hash) = hash else { return locked() };
    let Ok(mut active) = links().lock() else {
        return locked();
    };
    let key = (id.into(), alias.into());
    let Some(g) = active.get(&key) else {
        return locked();
    };
    if g.target_hash != hash {
        return locked();
    }
    if link_receipt(&g.home, id, hash) != Some(g.receiver)
        || link_receipt(&g.home, &g.source, &g.source_hash) != Some(g.sender)
    {
        active.remove(&key);
        return locked();
    }
    projection(Some(g), Instant::now())
}

// Called only after a successful local transaction. A failed or absent
// projection must never replace a sample with the UI's fallback.
pub(super) fn complete(
    id: &str,
    hash: &str,
    p: &Plan,
    status: &BTreeMap<String, &str>,
    response: &mut Value,
    now: i64,
) {
    let mut rows = vec![];
    for (alias, source) in &p.sources {
        if let Source::SharedField {
            component,
            field,
            unit,
        } = source
        {
            rows.push(
                json!({"alias":alias,"component":component,"field":field,"unit":unit,
                             "state":status.get(alias).copied().unwrap_or("locked")}),
            );
        }
    }
    if !rows.is_empty() {
        response["fieldLinks"] = Value::Array(rows);
    }
    if p.exports.is_empty() {
        return;
    }
    let Ok(mut active) = links().lock() else {
        return;
    };
    let instant = Instant::now();
    for g in active
        .values_mut()
        .filter(|g| g.source == id && g.source_hash == hash)
    {
        let eligible = p
            .bindings
            .get(&g.field)
            .is_some_and(|b| status.get(&b.source) == Some(&"ready"))
            && response["bindingErrors"]
                .as_array()
                .is_some_and(|errors| !errors.iter().any(|e| e == &g.field));
        g.sample = response["variables"][&g.field]
            .as_i64()
            .filter(|_| eligible)
            .map(|value| Sample {
                value,
                observed_at: now,
                at: instant,
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contract() -> Value {
        serde_json::from_str(include_str!(
            "../../../skills/petui/contracts/field-links-v1.json"
        ))
        .unwrap()
    }
    fn parse(d: &Value, r: &Value) -> Result<Declaration, String> {
        crate::app_services::parse(&serde_json::to_vec(d).unwrap(), r)
    }

    #[test]
    fn typed_contract_rejects_private_sources_and_bad_bindings() {
        let spec = contract();
        let r = &spec["runtime"];
        for (side, pointer, bad) in [
            ("source", "/exports/score/ttl_sec", json!(0)),
            ("source", "/exports/score/ttl_sec", json!(3601)),
            ("source", "/exports/score/unit", json!("unknown")),
            (
                "source",
                "/sources/progress",
                json!({"kind":"document","initial":{"value":13}}),
            ),
            ("target", "/sources/link/component", json!("../source")),
            ("target", "/bindings/score/pointer", json!("/unit")),
            ("target", "/bindings/score/pointer", json!("/token")),
            ("target", "/sources/link/field", json!("")),
        ] {
            let mut d = spec[side].clone();
            *d["content"][0].pointer_mut(pointer).unwrap() = bad;
            assert!(parse(&d, r).is_err(), "{pointer}");
        }
        for side in ["source", "target"] {
            assert!(parse(&spec[side], r).is_ok(), "{side}");
        }
    }

    #[test]
    fn field_link_expiry_and_revoke_cannot_leak_or_republish() {
        let dir = tempfile::tempdir().unwrap();
        let spec = contract();
        let r = &spec["runtime"];
        let a = parse(&spec["source"], r).unwrap();
        let b = parse(&spec["target"], r).unwrap();
        let ask = json!({"operation":"status"});
        let src = "lab-counter";
        let dst = "lab-receiver";
        let run = |id: &str, d: &Declaration, hash: &str| {
            request_installed(id, &dir.path().join(id), d, r, &ask, hash).unwrap()
        };
        assert_eq!(
            run(dst, &b, "bbbbbbbbbbbbbbbb")["sources"]["link"],
            "locked"
        );
        let key = (dst.to_string(), "link".to_string());
        let library = crate::component_library::library_root(dir.path());
        let selected = library.parent().unwrap().join("selected");
        std::fs::create_dir_all(&selected).unwrap();
        for (id, hash) in [(src, "aaaaaaaaaaaaaaaa"), (dst, "bbbbbbbbbbbbbbbb")] {
            std::fs::create_dir_all(library.join(id).join(hash)).unwrap();
            std::fs::write(
                selected.join(format!("{id}.json")),
                json!({"hash":hash,"importedAt":1}).to_string(),
            )
            .unwrap();
        }
        let grant = || {
            links().lock().unwrap().insert(
                key.clone(),
                Grant {
                    home: dir.path().into(),
                    sender: link_receipt(dir.path(), src, "aaaaaaaaaaaaaaaa").unwrap(),
                    receiver: link_receipt(dir.path(), dst, "bbbbbbbbbbbbbbbb").unwrap(),
                    source: src.into(),
                    source_hash: "aaaaaaaaaaaaaaaa".into(),
                    field: "score".into(),
                    unit: "percent".into(),
                    ttl_sec: 60,
                    target_hash: "bbbbbbbbbbbbbbbb".into(),
                    sample: None,
                },
            );
        };
        grant();
        assert_eq!(
            run(dst, &b, "bbbbbbbbbbbbbbbb")["variables"]["phase"],
            "offline"
        );
        run(src, &a, "wrong");
        assert_eq!(
            run(dst, &b, "bbbbbbbbbbbbbbbb")["variables"]["phase"],
            "offline"
        );
        run(src, &a, "aaaaaaaaaaaaaaaa");
        let ready = run(dst, &b, "bbbbbbbbbbbbbbbb");
        assert_eq!(ready["variables"], json!({"phase":"ready","score":37}));
        assert_eq!(ready["bindingErrors"], json!([]));
        assert_eq!(run(dst, &b, "older")["variables"]["score"], 0);
        assert_eq!(
            request(dst, dir.path(), &b, r, &ask).unwrap()["sources"]["link"],
            "locked"
        );
        let mut owner = links().lock().unwrap();
        let grant_ref = owner.get_mut(&key).unwrap();
        let at = grant_ref.sample.as_ref().unwrap().at;
        assert_eq!(
            projection(
                Some(grant_ref),
                at + std::time::Duration::from_millis(59999)
            )
            .1,
            "ready"
        );
        let (stale, phase) = projection(Some(grant_ref), at + std::time::Duration::from_secs(60));
        assert_eq!(phase, "stale");
        assert!(stale.get("value").is_none());
        drop(owner);
        let mut invalid = a.clone();
        invalid.content[0]["bindings"]["score"]["pointer"] = "/missing".into();
        run(src, &invalid, "aaaaaaaaaaaaaaaa");
        assert_eq!(
            run(dst, &b, "bbbbbbbbbbbbbbbb")["variables"]["phase"],
            "offline"
        );
        disable(src);
        assert_eq!(
            run(dst, &b, "bbbbbbbbbbbbbbbb")["sources"]["link"],
            "locked"
        );
        grant();
        library_mutation::<()>(dst, || Err("preserve".into())).unwrap_err();
        assert_eq!(
            run(dst, &b, "bbbbbbbbbbbbbbbb")["sources"]["link"],
            "offline"
        );
        library_mutation(dst, || Ok(())).unwrap();
        assert_eq!(
            run(dst, &b, "bbbbbbbbbbbbbbbb")["sources"]["link"],
            "locked"
        );
    }
    #[test]
    fn real_library_session_needs_both_revisions_and_revokes_on_upgrade() {
        use crate::component_library::{latest_application, publish_source};
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let home = root.join("home");
        let data = root.join("private");
        let suite = contract();
        let src = "lab-counter-install";
        let dst = "lab-screen-install";
        let install = |id: &str, role: &str, version: &str| {
            let dir = root.join(format!("{role}-{version}"));
            for sub in ["runtime", "assets", "pc"] {
                std::fs::create_dir_all(dir.join(sub)).unwrap();
            }
            let mut app = suite[role].clone();
            if role == "target" {
                app["content"][0]["sources"]["link"]["component"] = json!(src);
            }
            for (file, value) in [
                (
                    "component.json",
                    json!({"id":id,"name":"Progress","description":"Integration test","kind":"tool","version":version}),
                ),
                ("hachiapp.json", json!({"format":"hachiapp/1","id":id})),
                ("buttons.json", json!([])),
                ("runtime/widget.json", suite["runtime"].clone()),
                (
                    "negative-screen.json",
                    json!({"dashboard":suite["runtime"]["dashboard"]}),
                ),
                ("share.json", json!({"title":"Progress"})),
                ("pc/application.json", app),
            ] {
                std::fs::write(dir.join(file), serde_json::to_vec(&value).unwrap()).unwrap();
            }
            image::RgbImage::from_fn(640, 480, |x, y| {
                image::Rgb([24, if x < 60 && y < 60 { 180 } else { 40 }, 80])
            })
            .save(dir.join("pc/cover.png"))
            .unwrap();
            publish_source(&home, &dir).unwrap();
            latest_application(&home, id).unwrap().0
        };
        let source_hash = install(src, "source", "1.0.0");
        let target_hash = install(dst, "target", "1.0.0");
        let auth = |op: &str, hash: &str| {
            // Parallel tests also mutate unrelated test libraries. Production
            // fails closed on these changes, so resolve the test pair again.
            for _ in 0..25 {
                let result = desktop(
                    &home,
                    &data,
                    dst,
                    &json!({"operation":op,"alias":"link","versionHash":target_hash,"sourceHash":hash}),
                );
                if !matches!(&result,Err(e) if e.contains("组件库已变化")) {
                    return result;
                }
            }
            panic!("library did not settle")
        };
        let poll = |id: &str| {
            let (hash, d, r) = latest_application(&home, id).unwrap();
            request_installed(
                id,
                &data.join(id),
                &d,
                &r,
                &json!({"operation":"status"}),
                &hash,
            )
            .unwrap()
        };
        assert_eq!(
            auth("field-link-offer", "").unwrap()["sourceHash"],
            source_hash
        );
        assert_eq!(poll(dst)["sources"]["link"], "locked");
        assert!(auth("field-link-grant", "stale").is_err());
        crate::component_service_settings::set_enabled(&data.join(src), false).unwrap();
        assert!(auth("field-link-grant", &source_hash).is_err());
        crate::component_service_settings::set_enabled(&data.join(src), true).unwrap();
        auth("field-link-grant", &source_hash).unwrap();
        assert_eq!(poll(dst)["sources"]["link"], "offline");
        poll(src);
        assert_eq!(poll(dst)["variables"]["score"], 37);
        auth("field-link-revoke", "").unwrap();
        assert_eq!(poll(dst)["sources"]["link"], "locked");
        auth("field-link-grant", &source_hash).unwrap();
        poll(src);
        let upgraded = install(src, "source", "1.0.1");
        assert_eq!(poll(dst)["sources"]["link"], "locked");
        assert!(auth("field-link-grant", &source_hash).is_err());
        auth("field-link-grant", &upgraded).unwrap();
        poll(src);
        assert_eq!(poll(dst)["variables"]["score"], 37);
        // Re-select existing package directories. Changing to an older version
        // and back must not revive the grant, even without a receiver poll.
        install(src, "source", "1.0.0");
        install(src, "source", "1.0.1");
        assert_eq!(poll(dst)["sources"]["link"], "locked");
    }
}
