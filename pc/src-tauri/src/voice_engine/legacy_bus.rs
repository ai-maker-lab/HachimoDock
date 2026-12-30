//! Legacy Linux-board voice workers inherit their bus URL at spawn. Keep the
//! exact launch in memory under the voice lifecycle lock. A diagnostic PID
//! file or the health of port 8080 alone cannot identify a worker.
use crate::{bridge_runtime, managed_runtime};
use hachimi_core::lifecycle::Activity;
use std::{env, path::PathBuf, sync::MutexGuard};

const WAIT: &str = "正在等待本地 Bridge 发布会话服务端口。";

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum Endpoint {
    Managed(u16),
    Explicit(String),
}

impl Endpoint {
    fn select(url: Option<String>, port: Option<u16>) -> Result<Self, String> {
        if let Some(url) = url.filter(|s| !s.trim().is_empty()) {
            return Ok(Self::Explicit(url));
        }
        port.filter(|p| *p != 0)
            .map(Self::Managed)
            .ok_or_else(|| WAIT.into())
    }

    pub(crate) fn current() -> Result<Self, String> {
        let explicit = match env::var("VOICE_BUS_URL") {
            Ok(value) => Some(value),
            Err(env::VarError::NotPresent) => None,
            Err(_) => return Err("无法读取 VOICE_BUS_URL。".into()),
        };
        Self::select(explicit, bridge_runtime::ready().map(|c| c.ports.bus))
    }

    pub(crate) fn url(&self) -> String {
        match self {
            Self::Managed(port) => format!("http://127.0.0.1:{port}"),
            Self::Explicit(url) => url.clone(),
        }
    }

    // Never wait on a concurrent Bridge restart while holding the voice
    // lifecycle lock. Pin only the short mutation, never the readiness poll.
    pub(crate) fn pin(&self) -> Result<Option<MutexGuard<'static, ()>>, String> {
        let guard = match self {
            Self::Managed(_) => Some(
                crate::bridge_runtime_lifecycle_lock()
                    .try_lock()
                    .map_err(|_| WAIT)?,
            ),
            Self::Explicit(_) => None,
        };
        if Self::current()? != *self {
            return Err(WAIT.into());
        }
        Ok(guard)
    }
}

struct Launch {
    pid: u32,
    pid_path: PathBuf,
    agent: String,
    endpoint: Endpoint,
}

#[derive(Default)]
pub(crate) struct Service(Option<Launch>);

impl Service {
    pub(crate) fn remember(
        &mut self,
        pid: u32,
        path: &std::path::Path,
        agent: &str,
        endpoint: &Endpoint,
    ) {
        self.0 = Some(Launch {
            pid,
            pid_path: path.to_owned(),
            agent: agent.to_owned(),
            endpoint: endpoint.clone(),
        });
    }

    pub(crate) fn live_pid(&mut self) -> Result<Option<u32>, String> {
        let Some(launch) = &self.0 else {
            return Ok(None);
        };
        let pid = launch.pid;
        if managed_runtime::is_live(pid) {
            return Ok(Some(pid));
        }
        if !managed_runtime::confirmed_gone(pid) {
            return Err("无法核验语音服务进程。".into());
        }
        self.0 = None;
        Ok(None)
    }

    pub(crate) fn changed(&self, agent: &str, endpoint: &Endpoint) -> bool {
        self.0
            .as_ref()
            .is_some_and(|v| v.agent != agent || v.endpoint != *endpoint)
    }

    pub(crate) fn stop(&mut self) -> Result<(), String> {
        if let Some(v) = &self.0 {
            if !managed_runtime::stop(v.pid) && !managed_runtime::confirmed_gone(v.pid) {
                return Err("语音服务正在退出，请稍后重试。".into());
            }
            if crate::read_pid(&v.pid_path) == Some(v.pid) {
                let _ = std::fs::remove_file(&v.pid_path);
            }
            self.0 = None;
        }
        Ok(())
    }
}

fn idle(activity: Activity, composer: bool) -> bool {
    !activity.recording
        && !activity.playback
        && !activity.transfer
        && !activity.updating
        && !composer
}

pub(crate) fn require_idle(app: &tauri::AppHandle) -> Result<(), String> {
    if !idle(
        crate::desktop_window::activity(app),
        crate::desktop_agent::composer_busy(),
    ) {
        return Err("当前操作结束后将重试语音服务连接。".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cold_start_waits_for_the_actual_bus_and_honors_explicit_override() {
        assert!(Endpoint::select(None, None).is_err());
        assert!(Endpoint::select(Some(" ".into()), Some(0)).is_err());
        let url = "http://127.0.0.1:23456";
        let explicit = Endpoint::select(Some(url.into()), None).unwrap();
        assert_eq!(explicit.url(), url);
        let mut service = Service::default();
        service.remember(123, "fixture.pid".as_ref(), "codex", &explicit);
        let later = Endpoint::select(Some(url.into()), Some(43210)).unwrap();
        assert!(!service.changed("codex", &later));
    }

    #[test]
    fn script_and_spawn_share_the_selected_bus_even_when_the_default_is_busy() {
        let profile = crate::BridgeProfileFile::default();
        let url = "http://127.0.0.1:45201";
        let pairs = crate::build_voice_agent_env_pairs(&profile, url);
        let values: Vec<_> = pairs
            .iter()
            .filter_map(|(key, value)| (*key == "VOICE_BUS_URL").then_some(value.as_str()))
            .collect();
        assert_eq!(values, [url]);
        let exports = crate::build_voice_agent_env_exports(&profile, url);
        assert!(exports
            .lines()
            .any(|line| line == format!("export VOICE_BUS_URL='{url}'")));
    }

    #[test]
    fn only_a_changed_route_or_agent_requires_replacing_a_live_worker() {
        let first = Endpoint::select(None, Some(43210)).unwrap();
        let next = Endpoint::select(None, Some(43211)).unwrap();
        assert_eq!(first.url(), "http://127.0.0.1:43210");
        let mut service = Service::default();
        service.remember(123, "fixture.pid".as_ref(), "codex", &first);
        assert!(!service.changed("codex", &first));
        assert!(service.changed("claude-code", &first));
        assert!(service.changed("codex", &next));
        service.remember(124, "fixture.pid".as_ref(), "codex", &next);
        assert!(!service.changed("codex", &next));
    }

    #[test]
    fn automatic_replacement_waits_for_recording_and_other_live_operations() {
        let free = Activity::default();
        assert!(idle(free, false));
        assert!(!idle(free, true));
        for activity in [
            Activity {
                recording: true,
                ..free
            },
            Activity {
                playback: true,
                ..free
            },
            Activity {
                transfer: true,
                ..free
            },
            Activity {
                updating: true,
                ..free
            },
        ] {
            assert!(!idle(activity, false));
        }
    }
}
