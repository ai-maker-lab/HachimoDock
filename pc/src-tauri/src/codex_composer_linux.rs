use super::*;
use crate::device_voice_lifecycle::{OwnedProcessTree, WriterTermination};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc, Mutex,
};
use std::time::Duration;

struct Helper(Mutex<Child>);

impl OwnedProcessTree for Helper {
    fn terminate(&self) -> Result<(), String> {
        let mut child = self.0.lock().map_err(|_| "无法停止 Linux 输入桥")?;
        if child.try_wait().map_err(|e| e.to_string())?.is_none() {
            child.kill().map_err(|e| e.to_string())?;
        }
        child.wait().map(|_| ()).map_err(|e| e.to_string())
    }
    fn reaped_and_empty(&self) -> Result<bool, String> {
        Ok(self
            .0
            .lock()
            .map_err(|_| "无法核对输入桥状态")?
            .try_wait()
            .map_err(|e| e.to_string())?
            .is_some())
    }
}

fn spawn() -> Result<(Arc<Helper>, ChildStdin, BufReader<ChildStdout>), String> {
    let mut child = Command::new("/usr/bin/python3")
        .args(["-I", "-u", "-c", include_str!("linux_composer.py")])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "无法启动 Linux 辅助功能输入桥")?;
    let input = child.stdin.take().expect("piped stdin");
    let output = BufReader::new(child.stdout.take().expect("piped stdout"));
    Ok((Arc::new(Helper(Mutex::new(child))), input, output))
}

fn exchange(
    input: &mut ChildStdin,
    output: &mut BufReader<ChildStdout>,
    msg: &Value,
) -> Result<Value, String> {
    serde_json::to_writer(&mut *input, msg).map_err(|_| "输入桥已关闭")?;
    input
        .write_all(b"\n")
        .and_then(|_| input.flush())
        .map_err(|_| "输入桥已关闭")?;
    let mut line = String::new();
    output
        .read_line(&mut line)
        .map_err(|_| "无法读取 Linux 输入桥结果")?;
    let reply: Value = serde_json::from_str(&line).map_err(|_| "Linux 辅助功能服务不可用")?;
    if reply["ok"] == true {
        Ok(reply)
    } else {
        Err(reply["error"]
            .as_str()
            .unwrap_or("无法确认 Linux 输入操作")
            .into())
    }
}

impl CodexComposerBridge {
    pub fn is_agent_frontmost(agent: &str) -> bool {
        let Ok((owner, mut input, mut output)) = spawn() else {
            return false;
        };
        let msg = json!({"kind":"frontmost","agent":agent});
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(exchange(&mut input, &mut output, &msg));
        });
        let active =
            matches!(rx.recv_timeout(Duration::from_secs(2)), Ok(Ok(v)) if v["active"] == true);
        let _ = owner.terminate();
        active
    }

    pub(super) fn start_with_purpose(
        agent: &str,
        _link: &str,
        session: &str,
        title: &str,
        _cwd: &str,
        _purpose: &str,
        callback: impl Fn(CodexComposerEvent) + Send + Sync + 'static,
    ) -> Result<Self, String> {
        let (owner, mut input, mut output) = spawn()?;
        let begin = json!({"kind":"begin","agent":agent,"session":session,"title":title});
        let (ready_tx, ready_rx) = mpsc::channel();
        let (sender, receiver) = mpsc::channel::<ComposerCommand>();
        let failed = Arc::new(AtomicBool::new(false));
        let worker_failed = failed.clone();
        let child_owner = owner.clone();
        let handle = std::thread::spawn(move || {
            let ready = exchange(&mut input, &mut output, &begin).map(|_| ());
            let ok = ready.is_ok();
            let _ = ready_tx.send(ready);
            if ok {
                let mut pending = None;
                while let Some(command) = receive_latest_composer_command(&receiver, &mut pending) {
                    let kind = composer_command_kind(&command).to_owned();
                    if let Some(started) = command.started {
                        let _ = started.send(());
                    }
                    let result = exchange(&mut input, &mut output, &command.payload);
                    let ok = result.is_ok();
                    let phase = result
                        .as_ref()
                        .ok()
                        .and_then(|v| v["phase"].as_str())
                        .unwrap_or(&kind);
                    callback(CodexComposerEvent {
                        phase: phase.into(),
                        ok,
                        error: result.as_ref().err().cloned().unwrap_or_default(),
                    });
                    if let Some(tx) = command.response {
                        let _ = tx.send(result);
                    }
                    if (!ok && kind != "dispatch") || matches!(kind.as_str(), "release" | "confirm") {
                        break;
                    }
                }
            }
            worker_failed.store(true, Ordering::SeqCst);
            let _ = child_owner.terminate();
        });
        let readiness = ready_rx
            .recv_timeout(Duration::from_secs(7))
            .unwrap_or_else(|_| Err("Linux 辅助功能输入框定位超时".into()));
        if let Err(error) = readiness {
            let _ = owner.terminate();
            let _ = handle.join();
            return Err(error);
        }
        Ok(Self {
            sender,
            failed,
            closed: Arc::new(AtomicBool::new(false)),
            release_result: Mutex::new(None),
            termination: Some(WriterTermination::owned_process(Some(handle), owner)),
        })
    }
    pub fn start_current(
        agent: &str,
        callback: impl Fn(CodexComposerEvent) + Send + Sync + 'static,
    ) -> Result<Self, String> {
        Self::start_with_purpose(agent, "", "", "", "", "voice", callback)
    }
    pub fn start(
        session: &str,
        title: &str,
        cwd: &str,
        callback: impl Fn(CodexComposerEvent) + Send + Sync + 'static,
    ) -> Result<Self, String> {
        Self::start_with_purpose("codex", "", session, title, cwd, "voice", callback)
    }
    pub fn start_claude(
        session: &str,
        title: &str,
        cwd: &str,
        callback: impl Fn(CodexComposerEvent) + Send + Sync + 'static,
    ) -> Result<Self, String> {
        Self::start_with_purpose("claude-code", "", session, title, cwd, "voice", callback)
    }
    pub fn focus_session(session: &str, title: &str, cwd: &str) -> Result<(), String> {
        Self::start(session, title, cwd, |_| {})?.preserve_draft()
    }
    pub fn focus_claude_session(session: &str, title: &str, cwd: &str) -> Result<(), String> {
        Self::start_claude(session, title, cwd, |_| {})?.preserve_draft()
    }
}
