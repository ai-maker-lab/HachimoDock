//! Signed metadata binds the application, OS/architecture, version and exact bytes.
//! URLs are never part of the untrusted response. Hash while streaming to disk.
use base64::{engine::general_purpose::STANDARD, Engine};
use ring::signature::{UnparsedPublicKey, ED25519};
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};

pub const MAX_MANIFEST: usize = 32 * 1024;
pub const MAX_PACKAGE: u64 = 1 << 30;
const INVALID: &str = "更新清单无效或签名不匹配";
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    payload: String,
    signature: String,
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Release {
    schema: u8,
    app: String,
    channel: String,
    pub target: String,
    pub version: String,
    pub sha256: String,
    pub size: u64,
    pub notes: String,
}
impl Release {
    pub fn file_name(&self) -> String {
        let extension = match self.target.as_str() {
            "windows-x86_64" => "exe",
            "linux-x86_64" => "deb",
            _ => "dmg",
        };
        format!("{}.{}", self.sha256, extension)
    }
}

pub fn check_manifest(
    bytes: &[u8],
    public_key: &str,
    target: &str,
    current: &str,
) -> Result<Option<Release>, &'static str> {
    if bytes.len() > MAX_MANIFEST {
        return Err(INVALID);
    }
    let outer: Envelope = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
    let key = STANDARD.decode(public_key.trim()).map_err(|_| INVALID)?;
    let payload = STANDARD.decode(outer.payload).map_err(|_| INVALID)?;
    let sig = STANDARD.decode(outer.signature).map_err(|_| INVALID)?;
    UnparsedPublicKey::new(&ED25519, key)
        .verify(&payload, &sig)
        .map_err(|_| INVALID)?;
    let release: Release = serde_json::from_slice(&payload).map_err(|_| INVALID)?;
    if release.schema != 1
        || release.app != "com.petmanager.desktop"
        || release.channel != "stable"
        || !matches!(
            target,
            "darwin-aarch64" | "darwin-x86_64" | "windows-x86_64" | "linux-x86_64"
        )
        || release.target != target
        || !(1_048_576..=MAX_PACKAGE).contains(&release.size)
        || release.notes.len() > 4096
        || release.sha256.len() != 64
        || !release
            .sha256
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return Err(INVALID);
    }
    let next = Version::parse(&release.version).map_err(|_| INVALID)?;
    if !next.pre.is_empty() || !next.build.is_empty() {
        return Err(INVALID);
    }
    let current = Version::parse(current).map_err(|_| INVALID)?;
    Ok((next > current).then_some(release))
}

pub fn stream_package(
    mut input: impl Read,
    mut output: impl Write,
    release: &Release,
    mut progress: impl FnMut(u64),
) -> Result<(), &'static str> {
    let mut total = 0_u64;
    let mut buffer = [0u8; 65536];
    let mut hash = Sha256::new();
    loop {
        let n = input
            .read(&mut buffer)
            .map_err(|_| "更新下载中断，请重试")?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > release.size {
            return Err("更新包长度异常");
        }
        output
            .write_all(&buffer[..n])
            .map_err(|_| "无法写入更新包，请检查可用空间")?;
        hash.update(&buffer[..n]);
        progress(total);
    }
    if total != release.size || format!("{:x}", hash.finalize()) != release.sha256 {
        return Err("更新包校验失败，已取消安装");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::{
        rand::SystemRandom,
        signature::{Ed25519KeyPair, KeyPair},
    };
    fn fixture() -> (Ed25519KeyPair, String, Release) {
        let key = Ed25519KeyPair::from_pkcs8(
            Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
                .unwrap()
                .as_ref(),
        )
        .unwrap();
        let public = STANDARD.encode(key.public_key().as_ref());
        let release = Release {
            schema: 1,
            app: "com.petmanager.desktop".into(),
            channel: "stable".into(),
            target: "darwin-aarch64".into(),
            version: "0.1.329".into(),
            size: 1 << 20,
            sha256: format!("{:x}", Sha256::digest(vec![7u8; 1 << 20])),
            notes: "优化连接".into(),
        };
        (key, public, release)
    }
    fn sign(key: &Ed25519KeyPair, release: &Release) -> Vec<u8> {
        let data = serde_json::to_vec(release).unwrap();
        serde_json::to_vec(&serde_json::json!({"payload":STANDARD.encode(&data),"signature":STANDARD.encode(key.sign(&data))})).unwrap()
    }
    // Generated with Node.js using an independent,
    // disposable test key. Catch Node/Rust encoding and field drift.
    #[test]
    fn accepts_node_signed_fixture_only_with_fixture_key() {
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("test-envelope.json")).unwrap();
        let bytes = serde_json::to_vec(&fixture["signed"]).unwrap();
        let release = check_manifest(
            &bytes,
            fixture["verificationPublicBase64"].as_str().unwrap(),
            "windows-x86_64",
            "0.1.328",
        )
        .unwrap()
        .unwrap();
        assert_eq!(release.notes, "联调测试");
        assert!(check_manifest(
            &bytes,
            include_str!("../../../desktop-update.pub"),
            "windows-x86_64",
            "0.1.328"
        )
        .is_err());
    }
    #[test]
    fn binds_release_to_key_target_channel_and_newer_version() {
        let (key, public, mut r) = fixture();
        let manifest = sign(&key, &r);
        let read = |m: &[u8]| check_manifest(m, &public, "darwin-aarch64", "0.1.328");
        assert_eq!(read(&manifest).unwrap(), Some(r.clone()));
        assert!(check_manifest(&manifest, &public, "windows-x86_64", "0.1.328").is_err());
        assert!(check_manifest(&manifest, &fixture().1, "darwin-aarch64", "0.1.328").is_err());
        for v in ["0.1.329", "0.1.330"] {
            assert_eq!(
                check_manifest(&manifest, &public, "darwin-aarch64", v),
                Ok(None)
            );
        }
        let mut bad: serde_json::Value = serde_json::from_slice(&manifest).unwrap();
        bad["payload"] = serde_json::json!(STANDARD.encode(b"{}"));
        assert!(read(&serde_json::to_vec(&bad).unwrap()).is_err());
        r.channel = "dev".into();
        assert!(read(&sign(&key, &r)).is_err());
        r.channel = "stable".into();
        r.version = "0.1.350-beta".into();
        assert!(read(&sign(&key, &r)).is_err());
        r.version = "0.1.350".into();
        r.sha256 = "../".repeat(22);
        assert!(read(&sign(&key, &r)).is_err());
        assert!(read(&vec![b'a'; MAX_MANIFEST + 1]).is_err());
    }
    #[test]
    fn rejects_wrong_bytes_overrun_and_truncation() {
        let (_, _, r) = fixture();
        for (n, b) in [(r.size - 1, 7), (r.size + 1, 7), (r.size, 9), (r.size, 7)] {
            let mut out = Vec::new();
            let result = stream_package(std::io::repeat(b).take(n), &mut out, &r, |_| {});
            assert_eq!(result.is_ok(), n == r.size && b == 7);
            assert!(out.len() <= r.size as usize);
        }
    }
}
