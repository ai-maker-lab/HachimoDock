//! Offline inspection of the counters charged by the same WAMR runtime as the P4.
//! Each probe is a fresh instance. Keep the replay separate from automatic probes.
use super::{inspect_package_wasm, run_tool_with_stdout, run_wasm_checks};
use crate::clawpkg;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::ffi::OsString;
use std::io::{Read, Seek};
use std::path::Path;

pub(super) fn run(args: &[OsString]) -> Result<String, String> {
    let (package, trace) = match args {
        [file] => (file, None),
        [file, flag, trace] if flag == "--trace" => (file, Some(Path::new(trace))),
        _ => return Err("用法：petui profile-wasm <组件包> [--trace <game.trace>]".into()),
    };
    let (warnings, report) = inspect_package_wasm(Path::new(package), trace, inspect)?;
    let mut report = report.ok_or("组件包缺少 runtime/app.wasm")?;
    report["warnings"] = json!(warnings);
    Ok(report.to_string())
}

pub(super) fn inspect(module: &[u8], trace: Option<&Path>) -> Result<Value, String> {
    let (_, _, pages) = clawpkg::wasm_profile(module).ok_or("无效 WASM 模块")?;
    let mut runs = Vec::new();
    run_wasm_checks(module, trace, |mut cmd, path, replay, timeout, label| {
        let mut file = tempfile::tempfile().map_err(|e| e.to_string())?;
        cmd.arg("--profile").arg(path).args(replay);
        let stdout = file.try_clone().map_err(|e| e.to_string())?;
        run_tool_with_stdout(cmd, timeout, label, stdout.into()).map_err(|e| {
            if e.contains("cannot read module or trace") || e.contains("usage: petui-wasm-check") {
                format!("{e}\n请确认检查器支持 --profile，旧版请更新创作工具")
            } else {
                e
            }
        })?;
        file.rewind().map_err(|e| e.to_string())?;
        let mut bytes = Vec::new();
        file.take(8193)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        let mut run = decode(&bytes)?;
        if replay.is_none() && (run["frames"] != 132 || run["events"] != 12) {
            return Err("WASM 默认探测未覆盖完整输入序列".into());
        }
        run["source"] = json!(if replay.is_some() { "trace" } else { "probe" });
        runs.push(run);
        Ok(())
    })?;
    Ok(json!({
        "schema": 1,
        "moduleSha256":format!("{:x}", Sha256::digest(module)),
        "moduleBytes":module.len(), "maxModuleBytes":clawpkg::HACHI_MAX_MODULE_BYTES,
        "memoryPages":pages, "linearMemoryBytes":u32::from(pages) * 65536,
        "runs":runs
    }))
}

fn decode(bytes: &[u8]) -> Result<Value, String> {
    let invalid = || "WASM 预算报告缺失或版本不匹配，请更新创作工具".to_string();
    if bytes.len() > 8192 {
        return Err(invalid());
    }
    let mut report: Value = serde_json::from_slice(bytes).map_err(|_| invalid())?;
    if report["schema"] != 1 || report["instructionLimitPerCall"] != 160000 {
        return Err(invalid());
    }
    let frames = report["frames"].as_u64().ok_or_else(invalid)?;
    let events = report["events"].as_u64().ok_or_else(invalid)?;
    if frames.saturating_add(events) > 50000
        || frames + events == 0
        || report["pendingFrames"].as_u64().ok_or_else(invalid)? > frames
    {
        return Err(invalid());
    }
    let mut near_limit = Vec::new();
    for name in [
        "drawCalls",
        "drawPixels",
        "textLines",
        "textWork",
        "saveWrites",
        "tones",
        "serviceCalls",
        "credentialCalls",
    ] {
        let peak = &report["peaks"][name];
        let used = peak["used"].as_u64().ok_or_else(invalid)?;
        let limit = peak["limit"].as_u64().ok_or_else(invalid)?;
        if limit == 0 || peak["callback"].as_u64().ok_or_else(invalid)? > frames + events {
            return Err(invalid());
        }
        // Service attempts may exceed the host allowance and return an error to the guest.
        if u128::from(used) * 10 >= u128::from(limit) * 9 {
            near_limit.push(name);
        }
    }
    report["nearLimit"] = json!(near_limit);
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_and_legacy_checker_output_cannot_pass_as_a_profile() {
        for bytes in [
            &b"WAMR: 640x480, 132 steps passed"[..],
            br#"{"schema":1}"#,
            b"{}",
        ] {
            assert!(decode(bytes).is_err());
        }
        assert!(decode(&vec![b' '; 8193]).is_err());
    }
}
