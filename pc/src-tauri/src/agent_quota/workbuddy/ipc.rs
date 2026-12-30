//! Minimal WBIPC v1 client. Only WorkBuddy itself contacts the billing service.
//! There is no arbitrary HTTP or IPC forwarding entry point in the desktop API.
use base64::{
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
    Engine,
};
use ring::{
    digest, hmac,
    rand::{SecureRandom, SystemRandom},
};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufStream};
use zeroize::Zeroizing;

use super::{Discovery, Error, Result};

const MAX_FRAME: u64 = 1024 * 1024;
const SUMMARY: &str = "/billing/meter/get-user-resource-summary";
const FREE: &str = "/billing/meter/get-user-resource-free-packages";
const PAID: &str = "/billing/meter/get-user-resource-paid-packages";

fn transcript(server: bool, endpoint: &str, client_nonce: &str, server_nonce: &str) -> Vec<u8> {
    let domain = if server { "wbipc-s" } else { "wbipc-c" };
    let mut out = Vec::new();
    for part in [domain, "1", endpoint, client_nonce, server_nonce] {
        out.extend_from_slice(&(part.len() as u32).to_be_bytes());
        out.extend_from_slice(part.as_bytes());
    }
    out
}

struct Wire<S>(BufStream<S>);
impl<S: AsyncRead + AsyncWrite + Unpin> Wire<S> {
    async fn send(&mut self, data: Value) -> Result<()> {
        let mut b = serde_json::to_vec(&data).map_err(|_| Error::Protocol)?;
        b.push(b'\n');
        self.0.write_all(&b).await?;
        self.0.flush().await?;
        Ok(())
    }

    async fn receive(&mut self) -> Result<Value> {
        let mut b = Vec::new();
        (&mut self.0)
            .take(MAX_FRAME + 1)
            .read_until(b'\n', &mut b)
            .await?;
        if b.last() != Some(&b'\n') || b.len() as u64 > MAX_FRAME {
            return Err(Error::Protocol);
        }
        serde_json::from_slice(&b).map_err(|_| Error::Protocol)
    }

    async fn identify(&mut self, discovery: &Discovery) -> Result<()> {
        let mut nonce = [0; 16];
        SystemRandom::new()
            .fill(&mut nonce)
            .map_err(|_| Error::Authentication)?;
        let nonce = URL_SAFE_NO_PAD.encode(nonce);
        let secret = discovery.ticket.as_bytes();
        let digest = digest::digest(&digest::SHA256, secret);
        let tag = u64::from_be_bytes(digest.as_ref()[..8].try_into().unwrap());
        self.send(
            json!({"type":"session_hello","protocol_min":1,"protocol_max":1,
            "ticket_id":format!("{tag:016x}"),"client_nonce":nonce,
            "client":{"id":"hachimodock","kind":"app","version":env!("CARGO_PKG_VERSION")}}),
        )
        .await?;
        let challenge = self.receive().await?;
        if challenge["type"] != "session_challenge" {
            return Err(Error::Authentication);
        }
        let other = challenge["server_nonce"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 256)
            .ok_or(Error::Authentication)?;
        let proof = challenge["server_proof"]
            .as_str()
            .filter(|s| s.len() == 43)
            .and_then(|s| URL_SAFE_NO_PAD.decode(s).ok())
            .ok_or(Error::Authentication)?;
        let key = hmac::Key::new(hmac::HMAC_SHA256, secret);
        let message = |server| transcript(server, &discovery.endpoint, &nonce, other);
        hmac::verify(&key, &message(true), &proof).map_err(|_| Error::Authentication)?;
        let local = hmac::sign(&key, &message(false));
        self.send(
            json!({"type":"session_prove","client_proof":URL_SAFE_NO_PAD.encode(local.as_ref())}),
        )
        .await?;
        if self.receive().await?["type"] != "session_hello_ack" {
            return Err(Error::Authentication);
        }
        Ok(())
    }

    async fn rpc(&mut self, id: u32, method: &str, args: Value) -> Result<Value> {
        let mut frame = json!({"jsonrpc":"2.0","id":id,"method":method,"params":args});
        if id != 1 {
            frame["mode"] = json!("call");
        }
        self.send(frame).await?;
        let mut reply = self.receive().await?;
        if reply["id"] != id
            || reply["jsonrpc"] != "2.0"
            || !reply["error"].is_null()
            || !reply["result"].is_object()
        {
            return Err(Error::Protocol);
        }
        Ok(reply["result"].take())
    }
}

pub(super) struct Session<S> {
    wire: Wire<S>,
    method: String,
    id: u32,
}
impl<S: AsyncRead + AsyncWrite + Unpin> Session<S> {
    pub(super) async fn bind(socket: S, discovery: Discovery) -> Result<Self> {
        let mut wire = Wire(BufStream::new(socket));
        wire.identify(&discovery).await?;
        drop(discovery);
        let bound = wire
            .rpc(1, "broker/GetPipe", json!({"pipe":"wb.request"}))
            .await?;
        if !bound["methods"]
            .as_array()
            .is_some_and(|m| m.iter().any(|s| s == "http.fetch"))
        {
            return Err(Error::Protocol);
        }
        let channel = bound["channel"]
            .as_str()
            .filter(|s| {
                !s.is_empty()
                    && s.len() <= 256
                    && !s.contains('/')
                    && !s.chars().any(char::is_control)
            })
            .ok_or(Error::Protocol)?;
        Ok(Self {
            wire,
            method: format!("{channel}/http.fetch"),
            id: 1,
        })
    }

    pub(super) async fn summary(&mut self) -> Result<Value> {
        self.query(SUMMARY, json!({})).await
    }
    pub(super) async fn details(&mut self, paid: bool, body: Value) -> Result<Value> {
        self.query(if paid { PAID } else { FREE }, body).await
    }
    async fn query(&mut self, path: &str, body: Value) -> Result<Value> {
        self.id += 1;
        let body = serde_json::to_vec(&body).map_err(|_| Error::Protocol)?;
        let r=self.wire.rpc(self.id,&self.method,json!({
            "method":"POST","path":path,"headers":{"content-type":"application/json","accept":"application/json"},
            "body_b64":STANDARD.encode(body)
        })).await?;
        match r["status"].as_u64() {
            Some(200) => (),
            Some(401 | 403) => return Err(Error::ServiceDenied),
            Some(429) => return Err(Error::Busy),
            Some(500..=599) if path != SUMMARY => return Err(Error::DetailUnavailable),
            _ => return Err(Error::Protocol),
        }
        // Do not expose provider error text, headers or the full response to the caller.
        let encoded = r["body_b64"]
            .as_str()
            .filter(|s| s.len() <= 512 * 1024)
            .ok_or(Error::Protocol)?;
        let body = Zeroizing::new(STANDARD.decode(encoded).map_err(|_| Error::Protocol)?);
        let mut doc: Value = serde_json::from_slice(&body).map_err(|_| Error::Protocol)?;
        if !(doc["code"] == 0 || doc["code"] == "0" || doc["code"] == 200 || doc["code"] == "200")
            || !doc["data"].is_object()
        {
            return Err(Error::Protocol);
        }
        Ok(doc["data"].take())
    }
}

#[cfg(test)]
mod tests;
