//! The desktop retains one Bridge child. Its private credentials and both
//! listeners must refer to the same launch, even after an installer upgrade.
use std::{
    net::{Ipv4Addr, TcpListener},
    sync::Mutex,
    thread,
    time::Duration,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Ports {
    pub hook: u16,
    pub bus: u16,
}

impl Ports {
    pub const DEFAULT: Self = Self {
        hook: super::DEFAULT_BRIDGE_PORT,
        bus: super::DEFAULT_AGENT_BUS_PORT,
    };

    #[cfg(windows)]
    pub fn for_launch() -> Result<Self, String> {
        // The existing editor integrations discover only 23333..=23337.
        // Keep 23334 reserved for legacy installations. The bus is accessed
        // through the native capability and can use an OS-selected port.
        choose(Self::DEFAULT, &[23335, 23336, 23337], 5, || {
            thread::sleep(Duration::from_millis(250));
        })
    }

    #[cfg(not(windows))]
    pub fn for_launch() -> Result<Self, String> {
        // The Unix launcher still uses the fixed ports.
        choose(Self::DEFAULT, &[], 5, || {
            thread::sleep(Duration::from_millis(250));
        })
    }

    pub fn for_role(self, role: &str) -> Option<u16> {
        match role {
            "control" | "hook" => Some(self.hook),
            "read" => Some(self.bus),
            _ => None,
        }
    }
}

// Recheck after shutdown. Never infer current availability from an earlier
// health reply. Binding is only a selection hint, not proof of ownership.
fn choose(
    preferred: Ports,
    alternates: &[u16],
    retries: usize,
    mut wait: impl FnMut(),
) -> Result<Ports, String> {
    let bind = |port| TcpListener::bind((Ipv4Addr::LOCALHOST, port));
    for attempt in 0..=retries {
        if let (Ok(_hook), Ok(_bus)) = (bind(preferred.hook), bind(preferred.bus)) {
            return Ok(preferred);
        }
        if attempt < retries {
            wait();
        }
    }
    if alternates.is_empty() {
        return Err("本地服务端口尚未释放，请稍后重试。".into());
    }
    let hook = std::iter::once(preferred.hook)
        .chain(alternates.iter().copied())
        .find_map(|port| bind(port).ok())
        .ok_or("本地联动服务的可用端口均被占用，请退出旧版客户端后重试。")?;
    let bus = bind(preferred.bus)
        .or_else(|_| bind(0))
        .map_err(|_| "无法为 Agent 会话服务分配本地端口。")?;
    let port = |l: &TcpListener| {
        l.local_addr()
            .map(|a| a.port())
            .map_err(|_| "无法读取本地端口。".to_string())
    };
    Ok(Ports {
        hook: port(&hook)?,
        bus: port(&bus)?,
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Instance {
    pub pid: u32,
    pub ports: Ports,
}

impl Instance {
    pub fn owns_listeners(self) -> bool {
        if !super::bridge_http::available(self) {
            return false;
        }
        #[cfg(windows)]
        let owner = if super::bridge_http::is_native(self) {
            std::process::id()
        } else {
            self.pid
        };
        #[cfg(windows)]
        if !super::bridge_listener::owns_pair(owner, self.ports.hook, self.ports.bus) {
            return false;
        }
        super::managed_runtime::is_live(self.pid)
    }
}

// All mutations run inside bridge_runtime_lifecycle_lock. The PID file is
// for diagnostics and legacy launchers only, never the authority to stop.
#[derive(Default)]
struct Slot {
    child: Option<Instance>,
    ready: bool,
}

impl Slot {
    fn retire(&mut self, stop: impl FnOnce(u32) -> bool) -> Result<Option<Instance>, String> {
        if let Some(child) = self.child {
            if !stop(child.pid) {
                return Err("本地服务正在退出，请稍后重试。".into());
            }
        }
        self.ready = false;
        Ok(self.child.take())
    }
}

static PUBLISHED: std::sync::Condvar = std::sync::Condvar::new();
static SLOT: Mutex<Slot> = Mutex::new(Slot {
    child: None,
    ready: false,
});

fn slot() -> std::sync::MutexGuard<'static, Slot> {
    SLOT.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub(super) fn register(pid: u32, ports: Ports) -> Instance {
    let instance = Instance { pid, ports };
    *slot() = Slot {
        child: Some(instance),
        ready: false,
    };
    instance
}

pub(super) fn current() -> Option<Instance> {
    slot().child
}

pub(super) fn publish(instance: Instance) -> bool {
    let mut slot = slot();
    if slot.child != Some(instance) {
        return false;
    }
    slot.ready = true;
    PUBLISHED.notify_all();
    true
}

// Sleep while no managed Bridge is published. Check the very same slot
// under its lock so registration cannot race a transition into the wait.
pub(super) fn wait_for_publication() {
    drop(PUBLISHED.wait_while(slot(), |s| !s.ready));
}

pub(super) fn ready() -> Option<Instance> {
    let slot = slot();
    slot.child.filter(|c| {
        slot.ready && super::bridge_http::available(*c) && super::managed_runtime::is_live(c.pid)
    })
}

pub(super) fn retire() -> Result<Option<Instance>, String> {
    slot().retire(|pid| {
        super::managed_runtime::stop(pid) || super::managed_runtime::confirmed_gone(pid)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listener() -> TcpListener {
        TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap()
    }
    fn port(l: &TcpListener) -> u16 {
        l.local_addr().unwrap().port()
    }
    #[test]
    fn released_after_partial_health_is_not_a_conflict() {
        let mut hook = Some(listener());
        let bus = listener();
        let defaults = Ports {
            hook: port(hook.as_ref().unwrap()),
            bus: port(&bus),
        };
        drop(bus);
        let mut waits = 0;
        let ports = choose(defaults, &[], 3, || {
            waits += 1;
            drop(hook.take());
        })
        .unwrap();
        assert_eq!(ports, defaults);
        assert_eq!(waits, 1);
    }
    #[test]
    fn occupied_pair_is_not_contacted_or_adopted() {
        let (hook, bus, spare) = (listener(), listener(), listener());
        let defaults = Ports {
            hook: port(&hook),
            bus: port(&bus),
        };
        let spare_port = port(&spare);
        drop(spare);
        let other = choose(defaults, &[spare_port], 0, || unreachable!()).unwrap();
        assert_eq!(other.hook, spare_port);
        assert_ne!(other.bus, defaults.bus);
        assert_ne!(other.bus, other.hook);
        assert_eq!(other.for_role("control"), Some(other.hook));
        assert_eq!(other.for_role("hook"), Some(other.hook));
        assert_eq!(other.for_role("read"), Some(other.bus));
        assert_eq!(other.for_role("other"), None);
        for socket in [&hook, &bus] {
            socket.set_nonblocking(true).unwrap();
            assert_eq!(
                socket.accept().unwrap_err().kind(),
                std::io::ErrorKind::WouldBlock
            );
        }
        assert!(choose(defaults, &[defaults.bus], 0, || unreachable!()).is_err());
    }
    #[test]
    fn bus_only_conflict_keeps_the_primary_hook() {
        let (hook, bus) = (listener(), listener());
        let defaults = Ports {
            hook: port(&hook),
            bus: port(&bus),
        };
        drop(hook);
        let selected = choose(defaults, &[defaults.bus], 0, || unreachable!()).unwrap();
        assert_eq!(selected.hook, defaults.hook);
        assert_ne!(selected.bus, defaults.bus);
        assert!(choose(defaults, &[], 0, || unreachable!()).is_err());
    }
    #[test]
    fn failed_shutdown_preserves_owner_until_confirmed() {
        let child = Instance {
            pid: 41,
            ports: Ports::DEFAULT,
        };
        let mut slot = Slot {
            child: Some(child),
            ready: true,
        };
        assert!(slot.retire(|_| false).is_err());
        assert!(slot.ready);
        assert_eq!(slot.child, Some(child));
        assert_eq!(slot.retire(|pid| pid == child.pid).unwrap(), Some(child));
        assert_eq!(slot.child, None);
        assert!(!slot.ready);
        assert_eq!(slot.retire(|_| unreachable!()).unwrap(), None);
    }

    // Spawn the test binary as our own child, just like Node. Keep both
    // listeners alive until the parent stops the process through its handle.
    #[test]
    fn serving_child() {
        use std::io::{Read, Write};
        let Some(file) = std::env::var_os("HACHI_BRIDGE_TEST_ENDPOINTS") else {
            return;
        };
        let (hook, bus) = (listener(), listener());
        let ports = format!("{} {}", port(&hook), port(&bus));
        for (socket, body) in [
            (hook, r#"{"ok":true,"bridge":"clawd-status-bridge"}"#),
            (bus, r#"{"ok":true,"service":"agent-session-bus"}"#),
        ] {
            std::thread::spawn(move || {
                for mut client in socket.incoming().flatten() {
                    let mut request = [0; 1024];
                    let _ = client.read(&mut request);
                    let _ = write!(
                        client,
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{}",
                        body.len(),
                        body
                    );
                }
            });
        }
        std::fs::write(file, ports).unwrap();
        std::thread::sleep(Duration::from_secs(20));
    }

    #[test]
    fn private_child_and_both_listeners_survive_a_replaced_pid_file() {
        use std::process::{Command, Stdio};
        let temp = tempfile::tempdir().unwrap();
        let endpoints = temp.path().join("ports");
        let hint = temp.path().join("status-bridge.pid");
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "bridge_runtime::tests::serving_child"])
            .env("HACHI_BRIDGE_TEST_ENDPOINTS", &endpoints)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let pid = crate::remember_runtime_child(child, &hint).unwrap();
        struct Stop(u32);
        impl Drop for Stop {
            fn drop(&mut self) {
                let _ = crate::managed_runtime::stop(self.0);
            }
        }
        let _guard = Stop(pid);
        let ports = (0..150)
            .find_map(|_| {
                thread::sleep(Duration::from_millis(20));
                let line = std::fs::read_to_string(&endpoints).ok()?;
                let (a, b) = line.split_once(' ')?;
                Some(Ports {
                    hook: a.parse().ok()?,
                    bus: b.parse().ok()?,
                })
            })
            .expect("test service did not start");
        let instance = register(pid, ports);
        assert!(ready().is_none());
        assert!(crate::wait_for_bridge_ready(instance, 6, 50));
        std::fs::remove_file(&hint).unwrap();
        assert_eq!(ready(), Some(instance));
        let other = std::process::id().to_string();
        std::fs::write(&hint, &other).unwrap();
        assert!(crate::wait_for_bridge_ready(instance, 2, 50));
        crate::stop_managed_bridge(&hint).unwrap();
        assert_eq!(std::fs::read_to_string(&hint).unwrap(), other);
        assert!(crate::managed_runtime::confirmed_gone(pid));
        assert!(ready().is_none());
        assert!(current().is_none());
    }
}
