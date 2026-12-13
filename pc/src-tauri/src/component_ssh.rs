//! Bound widget SSH operations, including both ends of the streaming install.
//! Reading and writing through temporary handles avoids a blocked pipe before
//! the deadline, including clients that never read their input or close stdout.
use std::{
    io::{self, Read, Seek, Write},
    process::{Child, Command, ExitStatus, Output, Stdio},
    time::{Duration, Instant},
};

pub(crate) const OPTIONS: &[&str] = &[
    "-o",
    "StrictHostKeyChecking=accept-new",
    "-o",
    "BatchMode=yes",
    "-o",
    "ConnectTimeout=8",
    "-o",
    "ServerAliveInterval=5",
    "-o",
    "ServerAliveCountMax=2",
];
const MAX_RESPONSE: u64 = 512 * 1024;

struct Worker(Child);

impl Drop for Worker {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

impl Worker {
    fn wait(&mut self, deadline: Instant) -> io::Result<ExitStatus> {
        loop {
            if let Some(status) = self.0.try_wait()? {
                return Ok(status);
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(io::Error::new(io::ErrorKind::TimedOut, "SSH 组件操作超时"));
            }
            std::thread::sleep(remaining.min(Duration::from_millis(25)));
        }
    }
}

fn read_response(mut file: std::fs::File) -> io::Result<Vec<u8>> {
    file.rewind()?;
    let mut bytes = Vec::new();
    file.take(MAX_RESPONSE + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_RESPONSE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "设备组件响应过大",
        ));
    }
    Ok(bytes)
}

pub(crate) fn output(command: &mut Command, input: &[u8]) -> io::Result<Output> {
    let mut script = tempfile::tempfile()?;
    script.write_all(input)?;
    script.rewind()?;
    let stdout = tempfile::tempfile()?;
    let stderr = tempfile::tempfile()?;
    let mut process = Worker(
        command
            .stdin(script)
            .stdout(stdout.try_clone()?)
            .stderr(stderr.try_clone()?)
            .spawn()?,
    );
    let status = process.wait(Instant::now() + Duration::from_secs(25))?;
    Ok(Output {
        status,
        stdout: read_response(stdout)?,
        stderr: read_response(stderr)?,
    })
}

pub(crate) fn install(tar: &mut Command, ssh: &mut Command) -> Result<(), String> {
    stream(tar, ssh, Duration::from_secs(120))
}

fn stream(tar: &mut Command, ssh: &mut Command, timeout: Duration) -> Result<(), String> {
    let deadline = Instant::now() + timeout;
    let mut archive = Worker(
        tar.stdout(Stdio::piped())
            .spawn()
            .map_err(|e| format!("tar: {e}"))?,
    );
    let pipe = archive.0.stdout.take().ok_or("tar 输出不可用")?;
    let mut transfer = Worker(ssh.stdin(pipe).spawn().map_err(|e| format!("ssh: {e}"))?);
    // Command retains its Stdio handles. Drop the parent's read end before
    // waiting so tar notices a remote disconnect immediately.
    ssh.stdin(Stdio::null());
    let unknown = |e: io::Error| format!("SSH 安装结果未确认，请刷新设备组件清单：{e}");
    let transfer_status = transfer.wait(deadline).map_err(unknown)?;
    if !transfer_status.success() {
        return Err(format!(
            "SSH 安装结果未确认，请刷新设备组件清单：{transfer_status}"
        ));
    }
    let archive_status = archive.wait(deadline).map_err(unknown)?;
    if !archive_status.success() {
        return Err(format!(
            "SSH 安装结果未确认，请刷新设备组件清单：tar {archive_status}"
        ));
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn stalled_local_pair_is_reaped_without_retrying() {
        let mut tar = Command::new("/bin/sleep");
        let mut ssh = Command::new("/bin/sleep");
        let start = Instant::now();
        let err = stream(tar.arg("20"), ssh.arg("20"), Duration::from_millis(80)).unwrap_err();
        assert!(err.contains("安装结果未确认") && err.contains("超时"));
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn local_output_and_pipe_complete() {
        let bytes = vec![b'x'; 128 * 1024];
        let result = output(&mut Command::new("/bin/cat"), &bytes).unwrap();
        assert!(result.status.success());
        assert_eq!(result.stdout, bytes);
        stream(
            Command::new("/bin/echo").arg("test"),
            Command::new("/bin/cat").stdout(Stdio::null()),
            Duration::from_secs(5),
        )
        .unwrap();
    }
}
