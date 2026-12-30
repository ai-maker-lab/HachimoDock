//! Media and note commands remain bound to the route of the visible component.
use super::{component_events::pairing_revision, exchange_link_bounded, query_component_status,
            widget_data::{foreground, Route}, Peer};
use crate::usb_serial::UsbSerialManager;
use serde_json::{json,Value};
use std::time::{Duration,Instant};

const MAX: usize = 16382;

#[derive(Clone)]
pub(crate) struct Binding {
    route: Route,
    pairing:u64,
    pub source: String,
    pub instance: String,
    pub boot: String,
    pub capabilities: std::sync::Arc<Value>,
    wifi: Option<(Peer,u32)>,
}

impl Binding {
    pub fn open(id: &str, usb: &UsbSerialManager) -> Result<Self,String> {
        let pairing=pairing_revision();
        let (target,instance)=crate::component_app::av_view(id)?;
        if !target.local(usb) {return Err("组件连接已变化".into());}
        let (boot,capabilities,wifi)=match &target.route {
            Route::Usb{..} => {
                let (status,live)=usb.autostart_connection().ok_or("USB 连接已变化")?;
                if status.runtime!="esp-p4" || !matches!(&target.route,Route::Usb{board,connection} if *connection==live && board==&status.board_device_id) {
                    return Err("USB 组件连接身份不匹配".into());
                }
                (status.boot_id,status.capabilities,None)
            }
            Route::Wifi{board,boot} => {
                let peer=target.av_peer().ok_or("配对组件连接已失效")?;
                let _lane=foreground()?;
                let status=query_component_status(&peer).map_err(|_|"无线设备未响应能力查询")?;
                let snap=status.component_target.ok_or("固件未提供绑定到本次连接的能力")?;
                if snap.capabilities["widgetComponentAv"]!="paired-component-av-v1" {return Err("此固件未声明配对无线组件媒体能力".into());}
                if &snap.board_device_id!=board || &snap.boot_id!=boot {return Err("无线设备已更换或重启".into());}
                (boot.clone(),snap.capabilities,Some((peer,snap.association)))
            }
        };
        let b=Self{route:target.route,pairing,source:format!("app.{id}"),instance,boot,capabilities:capabilities.into(),wifi};
        if b.is_wifi() {
            let caps=b.request(usb,"caps",json!({})).map_err(|_|"设备未确认此组件的无线媒体和录音能力")?;
            if caps["version"]!=1 || caps["maxBody"]!=MAX || caps["maxCaptureBytes"]!=960000 {
                return Err("无线组件媒体协议或容量不兼容".into());
            }
        }
        Ok(b)
    }
    pub fn route(&self)->&Route {&self.route}
    pub fn board(&self)->&str {match &self.route {Route::Usb{board,..}|Route::Wifi{board,..}=>board}}
    pub fn is_wifi(&self)->bool {self.wifi.is_some()}
    pub fn generation(&self)->u64 {
        match &self.route {Route::Usb{connection,..}=>*connection, Route::Wifi{..}=>self.wifi.as_ref().unwrap().1.into()}
    }
    pub fn local(&self,usb:&UsbSerialManager)->bool {match &self.route {Route::Usb{connection,board}=>{let s=usb.status();s.connected && s.board_device_id==*board && s.boot_id==self.boot && s.connection_id==connection.to_string()},Route::Wifi{..}=>self.pairing==pairing_revision() && super::require_no_usb(usb).is_ok()}}
    pub fn request(&self,usb:&UsbSerialManager,topic:&str,payload:Value)->Result<Value,String> {
        let reply=self.status(usb,topic,payload)?;
        if reply["ok"]!=true {return Err("设备拒绝请求，请检查组件视图、会话、顺序及容量".into());}
        Ok(reply)
    }
    pub fn status(&self,usb:&UsbSerialManager,topic:&str,mut payload:Value)->Result<Value,String> {
        if !self.local(usb) {return Err("组件原连接已断开或更换".into());}
        if let Route::Usb{board,connection}=&self.route {
            if topic == "media/begin" && self.source.starts_with("app.") {
                if self.instance.is_empty() || payload["source"] != self.source {
                    return Err("组件播放实例已变化".into());
                }
                payload["hostInstance"] = json!(self.instance);
            }
            return usb.media_status_for_boot(board,*connection,&self.boot,topic,payload);
        }
        let (peer,assoc)=self.wifi.as_ref().ok_or("缺少无线连接")?;
        if topic=="media/begin" {payload["source"]=json!(self.source);}
        let body=frame(self.board(),&self.boot,*assoc,&json!({"source":self.source,"instance":self.instance,"topic":topic,"payload":payload}))?;
        let _lane=foreground()?;
        if !self.local(usb) {return Err("配对或连接已变化".into());}
        let deadline=Duration::from_millis(1000);
        let link=exchange_link_bounded(peer,25,&body,Some(MAX),deadline,Some(Instant::now()+deadline))
            .map_err(|_|"无线组件传输未获回执")?;
        if !self.local(usb) {return Err("无线组件回执已过期".into());}
        let reply:Value=serde_json::from_slice(&link.reply).map_err(|_|"无线组件回执格式无效")?;
        Ok(reply)
    }
    pub fn status_reconciled(&self, usb: &UsbSerialManager, topic: &str, payload: Value) -> Result<Value, String> {
        let first = self.status(usb, topic, payload.clone());
        let Err(err) = first else {
            return first;
        };
        if !self.is_wifi() || !self.local(usb) {
            return Err(err);
        }
        if topic == "media/query" {
            std::thread::sleep(Duration::from_millis(40));
            return self.status(usb, topic, payload).map_err(|_| err);
        }
        if topic != "media/chunk" {
            return Err(err);
        }
        let Some(seq) = payload["seq"].as_u64() else {
            return Err(err);
        };
        let Some(session_id) = payload["sessionId"].as_str().filter(|s| !s.is_empty()) else {
            return Err(err);
        };
        let Ok(receipt) = self.status(usb, "media/query", json!({"sessionId": session_id})) else {
            return Err(err);
        };
        if receipt["ok"] == true && receipt["sessionId"].as_str() == Some(session_id) {
            let next = receipt["nextSeq"].as_u64();
            if seq < u32::MAX as u64 && next == Some(seq + 1) {
                return Ok(receipt);
            }
            if next == Some(seq) {
                return self.status(usb, topic, payload);
            }
        }
        if receipt["ok"] == false
            && receipt["bufferedMs"].as_u64() == Some(0)
            && receipt["sessionId"].as_str() == Some("")
            && matches!(
                receipt["state"].as_str(),
                Some("idle" | "ended" | "interrupted" | "error")
            )
        {
            return Ok(receipt);
        }
        Err(err)
    }
    pub fn media(&self,usb:&UsbSerialManager,topic:&str,payload:Value)->Result<Value,String> {
        if self.is_wifi() && topic == "media/query" {
            let reply = self.status_reconciled(usb, topic, payload)?;
            if reply["ok"] != true {
                return Err("设备拒绝请求，请检查组件视图、会话、顺序及容量".into());
            }
            return Ok(reply);
        }
        let first=self.request(usb,topic,payload.clone());
        if first.is_ok() || !self.is_wifi() || topic!="media/chunk" {return first;}
        let seq=payload["seq"].as_u64().ok_or("音频序号无效")?;
        let receipt=self.media(usb,"media/query",json!({"sessionId":payload["sessionId"]}))?;
        if receipt["sessionId"]!=payload["sessionId"] {return Err("媒体会话已更换".into());}
        let next=receipt["nextSeq"].as_u64();
        if seq<u32::MAX as u64 && next==Some(seq+1) {return Ok(receipt);}
        if next!=Some(seq) {return Err("媒体序号不匹配".into());}
        self.request(usb,topic,payload)
    }
}

fn frame(board:&str,boot:&str,association:u32,json:&Value)->Result<Vec<u8>,String>{
    if board.len()!=15 || !board.starts_with("p4-") || !board[3..].bytes().all(|b|b.is_ascii_hexdigit()) ||
        boot.len()!=16 || !boot.bytes().all(|b|b.is_ascii_hexdigit()) || association==0 {return Err("无线设备身份无效".into());}
    let mut body=Vec::from(boot.as_bytes());
    body.extend(board.as_bytes());body.extend(association.to_be_bytes());
    serde_json::to_writer(&mut body,json).map_err(|_|"组件请求无效")?;
    if body.len()>MAX {return Err("组件媒体帧超过容量".into());}
    Ok(body)
}

/// Project only the transport fields consumed by media surfaces.
pub(crate) struct Board {
    pub connected:bool, pub board_device_id:String, pub capabilities:std::sync::Arc<Value>
}
pub fn board_status(usb:&UsbSerialManager,binding:Option<&Binding>)->Board{
    if let Some(b)=binding {return Board{connected:b.local(usb),board_device_id:b.board().into(),capabilities:b.capabilities.clone()};}
    let s=usb.status();Board{connected:s.connected,board_device_id:s.board_device_id,capabilities:s.capabilities.into()}
}

use std::sync::Mutex;
const RADIO_CACHE_TTL: Duration = Duration::from_secs(3);
const RADIO_RETIRED_TTL: Duration = Duration::from_secs(5);
const RADIO_IDLE_REFRESH: Duration = Duration::from_secs(6);
const RADIO_MAX_CONSECUTIVE_ERRORS: u32 = 3;
static RADIO:Mutex<Option<(Binding,Instant)>>=Mutex::new(None);
static RETIRED_RADIO:Mutex<Option<(Binding,Instant)>>=Mutex::new(None);

pub fn radio(id:&str,usb:&UsbSerialManager)->Option<Binding>{
    let cached=RADIO.lock().ok()?;
    let (b,seen)=cached.as_ref()?;
    (seen.elapsed()<RADIO_CACHE_TTL && b.source.strip_prefix("pc.")==Some(id) && b.local(usb)).then(||b.clone())
}
/// Resolve an active or recently retired Wi-Fi radio binding for an exact
/// connection key so an in-flight chunk/query/stop can still obtain a real
/// hardware stopped-state proof even if the 350ms poll cleared RADIO first.
pub fn radio_for_connection(id:&str,usb:&UsbSerialManager,connection:&str)->Option<Binding>{
    if let Some(b)=radio(id,usb) {
        if b.radio_key()==connection {return Some(b);}
    }
    let retired=RETIRED_RADIO.lock().ok()?;
    let (b,at)=retired.as_ref()?;
    (at.elapsed()<RADIO_RETIRED_TTL && b.source.strip_prefix("pc.")==Some(id) && b.radio_key()==connection && b.local(usb)).then(||b.clone())
}
impl Binding {
    pub fn radio_key(&self)->String{
        format!("wifi-{}-{}-{}",self.pairing,self.generation(),self.instance)
    }
}
#[derive(Default)]
struct RadioPollState {
    target: Option<(Binding, Instant)>,
    visible_before: bool,
    consecutive_errors: u32,
}
fn parse_radio_poll_visible(b: &Binding, r: &Value) -> Option<(Binding, Value)> {
    let source = r["source"].as_str()?;
    let instance = r["instance"].as_str()?;
    if !source
        .strip_prefix("pc.")
        .is_some_and(crate::component_extension::valid_id)
        || instance.len() != 17
        || !instance
            .bytes()
            .all(|c| c.is_ascii_hexdigit() || c == b'-')
        || r["event"]["source"] != source
    {
        return None;
    }
    let mut view = b.clone();
    view.source = source.into();
    view.instance = instance.into();
    Some((view, r["event"].clone()))
}
fn radio_cache_fresh(
    cache: &Option<(Binding, Instant)>,
    usb: &UsbSerialManager,
    now: Instant,
) -> bool {
    cache.as_ref().is_some_and(|(b, seen)| {
        now.saturating_duration_since(*seen) < RADIO_CACHE_TTL && b.local(usb)
    })
}
fn radio_needs_refresh(state: &RadioPollState, usb: &UsbSerialManager, now: Instant) -> bool {
    match &state.target {
        None => true,
        Some((b, seen)) => {
            !b.local(usb)
                || state.consecutive_errors >= RADIO_MAX_CONSECUTIVE_ERRORS
                || (!state.visible_before
                    && now.saturating_duration_since(*seen) > RADIO_IDLE_REFRESH)
        }
    }
}
fn apply_radio_poll_reply(
    state: &mut RadioPollState,
    cache: &mut Option<(Binding, Instant)>,
    usb: &UsbSerialManager,
    b: &Binding,
    reply: Result<Value, String>,
    now: Instant,
) -> Option<(Binding, Value)> {
    match reply {
        Ok(r) => {
            state.consecutive_errors = 0;
            if let Some((view, event)) = parse_radio_poll_visible(b, &r) {
                if let Some((prev, _)) = cache.as_ref() {
                    if prev.radio_key() != view.radio_key() {
                        if let Ok(mut retired) = RETIRED_RADIO.lock() {
                            *retired = Some((prev.clone(), now));
                        }
                    }
                }
                *cache = Some((view.clone(), now));
                state.visible_before = true;
                Some((view, event))
            } else {
                if let Some((prev, _)) = cache.take() {
                    if let Ok(mut retired) = RETIRED_RADIO.lock() {
                        *retired = Some((prev, now));
                    }
                }
                state.visible_before = false;
                None
            }
        }
        Err(_) => {
            state.consecutive_errors = state.consecutive_errors.saturating_add(1);
            state.visible_before = radio_cache_fresh(cache, usb, now);
            None
        }
    }
}
fn probe_radio_target_with(
    usb: &UsbSerialManager,
    visible: bool,
    load: impl FnOnce() -> Option<Peer>,
    query: impl FnOnce(&Peer) -> std::io::Result<super::LanDeviceStatus>,
) -> Option<Binding> {
    let pairing = pairing_revision();
    let (peer, status) = if visible {
        let _lane = super::widget_data::foreground().ok()?;
        super::require_no_usb(usb).ok()?;
        let peer = load()?;
        let status = query(&peer).ok()?;
        (peer, status)
    } else {
        let _lane = super::widget_data::background(usb)?;
        let peer = load()?;
        let status = query(&peer).ok()?;
        (peer, status)
    };
    let t = status.component_target?;
    if t.capabilities["widgetComponentAv"] != "paired-component-av-v1" {
        return None;
    }
    Some(Binding {
        route: Route::Wifi {
            board: t.board_device_id,
            boot: t.boot_id.clone(),
        },
        boot: t.boot_id,
        pairing,
        source: String::new(),
        instance: String::new(),
        capabilities: t.capabilities.into(),
        wifi: Some((peer, t.association)),
    })
}
fn probe_radio_target(usb: &UsbSerialManager, visible: bool) -> Option<Binding> {
    probe_radio_target_with(usb, visible, super::load_peer, query_component_status)
}
fn radio_worker_step(
    state: &mut RadioPollState,
    cache: &Mutex<Option<(Binding, Instant)>>,
    usb: &UsbSerialManager,
    clock: impl Fn() -> Instant,
    probe: impl FnOnce(bool) -> Option<Binding>,
    poll: impl FnOnce(&Binding) -> Result<Value, String>,
) -> Option<(Binding, Value)> {
    if state.target.as_ref().is_some_and(|(b, _)| !b.local(usb)) {
        state.target = None;
        state.consecutive_errors = 0;
        state.visible_before = false;
        let mut guard = cache.lock().unwrap();
        if guard.as_ref().is_some_and(|(b, _)| !b.local(usb)) {
            *guard = None;
        }
    }
    let now = clock();
    if radio_needs_refresh(state, usb, now) {
        if let Some(fresh) = probe(state.visible_before) {
            state.target = Some((fresh, clock()));
            state.consecutive_errors = 0;
        } else if state.target.is_none()
            || state.consecutive_errors >= RADIO_MAX_CONSECUTIVE_ERRORS
            || !state.visible_before
        {
            let guard = cache.lock().unwrap();
            state.visible_before = radio_cache_fresh(&guard, usb, clock());
            return None;
        }
    }
    let b = state.target.as_ref()?.0.clone();
    let reply = poll(&b);
    let mut guard = cache.lock().unwrap();
    apply_radio_poll_reply(state, &mut guard, usb, &b, reply, clock())
}
pub fn radio_worker(usb:UsbSerialManager){
    std::thread::spawn(move||{
        let mut state = RadioPollState::default();
        loop {
            let interval = Duration::from_millis(if state.visible_before { 350 } else { 1800 });
            if state.target.is_none() && !state.visible_before {
                super::idle_poll::wait(interval);
            } else {
                std::thread::sleep(interval);
            }
            if let Some((view,event)) = radio_worker_step(
                &mut state,
                &RADIO,
                &usb,
                Instant::now,
                |visible| probe_radio_target(&usb, visible),
                |b| b.request(&usb, "media/poll", json!({})),
            ) {
                crate::component_media::radio_event(&view,event);
            }
        }
    });
}

#[cfg(test)]
mod tests{
    use super::*;
    use super::super::{aead,confirmation_tests::{accept,assert_no_replay},nonce,session_key};
    use std::io::{Read,Write};
    use std::net::TcpListener;
    const BOOT:&str="0011223344556677";
    const BOARD:&str="p4-001122334455";
    const KEY:[u8;16]=[37;16];

    #[test]
    fn identity_and_complete_body_limit_include_prefix(){
        let mut data=json!({"text":""});
        let overhead=frame(BOARD,BOOT,7,&data).unwrap().len();
        data["text"]=json!("a".repeat(MAX-overhead));
        let packet=frame(BOARD,BOOT,7,&data).unwrap();
        assert_eq!(packet.len(),MAX);
        assert_eq!(&packet[..16],BOOT.as_bytes());assert_eq!(&packet[16..31],BOARD.as_bytes());
        assert_eq!(&packet[31..35],&7u32.to_be_bytes());
        data["text"]=json!("a".repeat(MAX-overhead+1));
        assert!(frame(BOARD,BOOT,7,&data).is_err());
        for (b,r,a) in [("p4-zz1122334455",BOOT,7),(BOARD,"old",7),(BOARD,BOOT,0)]{
            assert!(frame(b,r,a,&json!({})).is_err());
        }
    }

    fn receive(listener:&TcpListener,topic:&str,seq:Option<u64>,reply:Option<Value>){
        let mut stream=accept(listener);
        let mut client=[0;16];stream.read_exact(&mut client).unwrap();
        let server=*uuid::Uuid::new_v4().as_bytes();
        stream.write_all(&server).unwrap();
        let key=session_key(&KEY,&client,&server);
        let mut h=[0;3];stream.read_exact(&mut h).unwrap();assert_eq!(h[0],25);
        let len=u16::from_be_bytes([h[1],h[2]]) as usize;
        let mut cipher=vec![0;len+16];stream.read_exact(&mut cipher).unwrap();
        let p=key.open_in_place(nonce(0),aead::Aad::from(h),&mut cipher).unwrap();
        assert_eq!(&p[..16],BOOT.as_bytes());assert_eq!(&p[16..31],BOARD.as_bytes());assert_eq!(&p[31..35],&7u32.to_be_bytes());
        let obj:Value=serde_json::from_slice(&p[35..]).unwrap();
        assert_eq!(obj["source"],"app.journal");assert_eq!(obj["instance"],"a-1");
        assert_eq!(obj["topic"],topic);assert_eq!(obj["payload"]["seq"].as_u64(),seq);
        if let Some(reply)=reply{
            let mut body=serde_json::to_vec(&reply).unwrap();let n=(body.len() as u16).to_be_bytes();
            key.seal_in_place_append_tag(nonce(1),aead::Aad::from([25,h[1],h[2],n[0],n[1]]),&mut body).unwrap();
            stream.write_all(&n).unwrap();stream.write_all(&body).unwrap();
        }
    }
    fn paired(listener:&TcpListener)->Binding{
        Binding{route:Route::Wifi{board:BOARD.into(),boot:BOOT.into()},pairing:pairing_revision(),
          source:"app.journal".into(),instance:"a-1".into(),boot:BOOT.into(),capabilities:json!({}).into(),
          wifi:Some((Peer{address:listener.local_addr().unwrap(),key:zeroize::Zeroizing::new(KEY)},7))}
    }
    #[test]
    fn missing_chunk_ack_reconciles_only_same_session_and_exact_sequence(){
        for (next,session,success,replay) in [(5,"music-test",true,false),(4,"music-test",true,true),(7,"music-test",false,false),(4,"music-new",false,false)]{
            let listener=TcpListener::bind("127.0.0.1:0").unwrap();let b=paired(&listener);
            let worker=std::thread::spawn(move||{
                receive(&listener,"media/chunk",Some(4),None);
                receive(&listener,"media/query",None,Some(json!({"ok":true,"sessionId":session,"nextSeq":next})));
                if replay{receive(&listener,"media/chunk",Some(4),Some(json!({"ok":true,"sessionId":session,"nextSeq":5})));}
                listener
            });
            let result=b.media(&UsbSerialManager::new(),"media/chunk",json!({"sessionId":"music-test","seq":4,"data":"synthetic"}));
            assert_eq!(result.is_ok(),success);assert_no_replay(worker.join().unwrap());
        }
    }
    #[test]
    fn uncertain_note_start_and_cancelled_pairing_do_not_replay(){
        let listener=TcpListener::bind("127.0.0.1:0").unwrap();let mut b=paired(&listener);
        let worker=std::thread::spawn(move||{receive(&listener,"notes/start",None,None);listener});
        let usb=UsbSerialManager::new();let token=json!({"captureOwner":"lan-note-test"});
        assert!(b.request(&usb,"notes/start",token.clone()).is_err());
        b.pairing=b.pairing.wrapping_sub(1);
        assert!(b.request(&usb,"notes/stop",token).is_err());
        assert_no_replay(worker.join().unwrap());
    }

    #[test]
    fn status_reconciled_handles_ack_loss_single_replay_explicit_rejection_and_terminal_stop() {
        let usb = UsbSerialManager::new();
        let chunk = json!({"sessionId":"music-radio","seq":4,"data":"synthetic"});

        // 1. nextSeq == seq + 1 => already accepted by device, no replay.
        {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let b = paired(&listener);
            let worker = std::thread::spawn(move || {
                receive(&listener, "media/chunk", Some(4), None);
                receive(
                    &listener,
                    "media/query",
                    None,
                    Some(json!({"ok":true,"sessionId":"music-radio","nextSeq":5,"bufferedMs":320,"state":"playing"})),
                );
                listener
            });
            let reply = b.status_reconciled(&usb, "media/chunk", chunk.clone()).unwrap();
            assert_eq!(reply["ok"], true);
            assert_eq!(reply["nextSeq"], 5);
            assert_no_replay(worker.join().unwrap());
        }

        // 2. nextSeq == seq => chunk never arrived, replay once and return replay reply.
        {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let b = paired(&listener);
            let worker = std::thread::spawn(move || {
                receive(&listener, "media/chunk", Some(4), None);
                receive(
                    &listener,
                    "media/query",
                    None,
                    Some(json!({"ok":true,"sessionId":"music-radio","nextSeq":4,"bufferedMs":240,"state":"playing"})),
                );
                receive(
                    &listener,
                    "media/chunk",
                    Some(4),
                    Some(json!({"ok":true,"sessionId":"music-radio","nextSeq":5,"bufferedMs":320,"state":"playing"})),
                );
                listener
            });
            let reply = b.status_reconciled(&usb, "media/chunk", chunk.clone()).unwrap();
            assert_eq!(reply["ok"], true);
            assert_eq!(reply["nextSeq"], 5);
            assert_no_replay(worker.join().unwrap());
        }

        // 3. Explicit ok:false response passes through unchanged without query or replay.
        {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let b = paired(&listener);
            let worker = std::thread::spawn(move || {
                receive(
                    &listener,
                    "media/chunk",
                    Some(4),
                    Some(json!({"ok":false,"sessionId":"music-radio","bufferedMs":640,"state":"playing","message":"音乐缓冲区已满"})),
                );
                listener
            });
            let reply = b.status_reconciled(&usb, "media/chunk", chunk.clone()).unwrap();
            assert_eq!(reply["ok"], false);
            assert_eq!(reply["message"], "音乐缓冲区已满");
            assert_no_replay(worker.join().unwrap());
        }

        // 4. Dropped chunk ACK followed by terminal stopped query returns the stopped receipt.
        for terminal in ["idle", "ended", "interrupted", "error"] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let b = paired(&listener);
            let state_name = terminal.to_string();
            let worker = std::thread::spawn(move || {
                receive(&listener, "media/chunk", Some(4), None);
                receive(
                    &listener,
                    "media/query",
                    None,
                    Some(json!({"ok":false,"sessionId":"","bufferedMs":0,"state":state_name,"message":"音乐会话不匹配"})),
                );
                listener
            });
            let reply = b.status_reconciled(&usb, "media/chunk", chunk.clone()).unwrap();
            assert_eq!(reply["ok"], false);
            assert_eq!(reply["bufferedMs"], 0);
            assert_eq!(reply["sessionId"], "");
            assert_eq!(reply["state"], terminal);
            assert_no_replay(worker.join().unwrap());
        }

        // 5. Mismatched sessionId or non-adjacent nextSeq returns Err without replay.
        {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let b = paired(&listener);
            let worker = std::thread::spawn(move || {
                receive(&listener, "media/chunk", Some(4), None);
                receive(
                    &listener,
                    "media/query",
                    None,
                    Some(json!({"ok":true,"sessionId":"music-other","nextSeq":5,"bufferedMs":200,"state":"playing"})),
                );
                listener
            });
            assert!(b.status_reconciled(&usb, "media/chunk", chunk.clone()).is_err());
            assert_no_replay(worker.join().unwrap());
        }

        // 6. Non-chunk, non-query topic never reconciles or replays.
        {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let b = paired(&listener);
            let worker = std::thread::spawn(move || {
                receive(&listener, "media/begin", None, None);
                listener
            });
            assert!(b.status_reconciled(&usb, "media/begin", json!({"sessionId":"music-radio"})).is_err());
            assert_no_replay(worker.join().unwrap());
        }

        // 7. Read-only media/query retries once on transient Wi-Fi transport drop,
        //    both in status_reconciled() and in media(), without retrying ok:false.
        {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let b = paired(&listener);
            let worker = std::thread::spawn(move || {
                receive(&listener, "media/query", None, None);
                receive(
                    &listener,
                    "media/query",
                    None,
                    Some(json!({"ok":true,"sessionId":"music-radio","bufferedMs":320,"state":"playing"})),
                );
                listener
            });
            let reply = b.media(&usb, "media/query", json!({"sessionId":"music-radio"})).unwrap();
            assert_eq!(reply["ok"], true);
            assert_eq!(reply["bufferedMs"], 320);
            assert_no_replay(worker.join().unwrap());
        }
        {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let b = paired(&listener);
            let worker = std::thread::spawn(move || {
                receive(
                    &listener,
                    "media/query",
                    None,
                    Some(json!({"ok":false,"sessionId":"","bufferedMs":0,"state":"idle","message":"音乐会话不匹配"})),
                );
                listener
            });
            assert!(b.media(&usb, "media/query", json!({"sessionId":"music-radio"})).is_err());
            assert_no_replay(worker.join().unwrap());
        }
    }

    #[test]
    fn radio_worker_preserves_fresh_cache_on_transient_error_and_avoids_6s_visible_refresh() {
        let usb = UsbSerialManager::new();
        let peer = Peer {
            address: "127.0.0.1:29461".parse().unwrap(),
            key: zeroize::Zeroizing::new(KEY),
        };
        let make_binding = |assoc: u32| Binding {
            route: Route::Wifi {
                board: BOARD.into(),
                boot: BOOT.into(),
            },
            pairing: pairing_revision(),
            source: String::new(),
            instance: String::new(),
            boot: BOOT.into(),
            capabilities: json!({"widgetComponentAv":"paired-component-av-v1"}).into(),
            wifi: Some((peer.clone(), assoc)),
        };
        let visible_reply = || {
            Ok(json!({
                "ok": true,
                "source": "pc.city-radio",
                "instance": "00000001-00000002",
                "event": {"source": "pc.city-radio", "operation": "visibility", "visible": true}
            }))
        };
        let base = Instant::now();
        let now = std::cell::Cell::new(base);
        let cache = Mutex::new(None);
        let mut state = RadioPollState::default();

        // Initial discovery when idle populates target and RADIO cache.
        let dispatched = radio_worker_step(
            &mut state,
            &cache,
            &usb,
            || now.get(),
            |visible| {
                assert!(!visible);
                Some(make_binding(7))
            },
            |_| visible_reply(),
        );
        assert!(dispatched.is_some());
        assert!(state.visible_before);
        assert_eq!(state.consecutive_errors, 0);
        assert_eq!(cache.lock().unwrap().as_ref().unwrap().0.source, "pc.city-radio");

        // After > 6s while visible, radio_worker must NOT clear target or re-probe.
        now.set(base + Duration::from_secs(20));
        let dispatched = radio_worker_step(
            &mut state,
            &cache,
            &usb,
            || now.get(),
            |_| panic!("visible radio target must not be cleared or re-probed after 6s"),
            |_| visible_reply(),
        );
        assert!(dispatched.is_some());
        assert!(state.visible_before);

        // Single transient Err keeps RADIO cache intact and visible_before true (350ms retry).
        now.set(base + Duration::from_secs(21));
        let dispatched = radio_worker_step(
            &mut state,
            &cache,
            &usb,
            || now.get(),
            |_| panic!("single transient error must not invalidate target"),
            |_| Err("无线组件传输未获回执".into()),
        );
        assert!(dispatched.is_none());
        assert_eq!(state.consecutive_errors, 1);
        assert!(state.visible_before, "fresh cache must keep 350ms cadence");
        assert!(cache.lock().unwrap().is_some(), "single error must not wipe RADIO cache");

        // Two more errors reach the threshold (3), still keeping cache fresh (< 3s).
        for expected_err in [2u32, 3u32] {
            now.set(base + Duration::from_secs(21) + Duration::from_millis(350 * u64::from(expected_err)));
            let _ = radio_worker_step(
                &mut state,
                &cache,
                &usb,
                || now.get(),
                |_| panic!("must not re-probe before 3 consecutive errors complete"),
                |_| Err("无线组件传输未获回执".into()),
            );
            assert_eq!(state.consecutive_errors, expected_err);
            assert!(state.visible_before);
            assert!(cache.lock().unwrap().is_some());
        }

        // Next tick after 3 consecutive errors probes with visible == true (foreground lane).
        // If probe returns None, old target is retained until a replacement is ready.
        now.set(base + Duration::from_secs(22));
        let probed_visible = std::cell::Cell::new(None);
        let _ = radio_worker_step(
            &mut state,
            &cache,
            &usb,
            || now.get(),
            |visible| {
                probed_visible.set(Some(visible));
                None
            },
            |_| panic!("failed recovery probe skips stale poll"),
        );
        assert_eq!(probed_visible.get(), Some(true));
        assert!(state.target.is_some(), "must not clear old target until replacement is ready");
        assert!(state.visible_before);

        // Successful recovery probe swaps in new association and resets consecutive_errors.
        now.set(base + Duration::from_millis(22_400));
        let dispatched = radio_worker_step(
            &mut state,
            &cache,
            &usb,
            || now.get(),
            |visible| {
                assert!(visible);
                Some(make_binding(8))
            },
            |b| {
                assert_eq!(b.generation(), 8);
                visible_reply()
            },
        );
        assert!(dispatched.is_some());
        assert_eq!(state.consecutive_errors, 0);
        assert_eq!(state.target.as_ref().unwrap().0.generation(), 8);

        // Explicit Ok({"ok": true}) without source confirms component exited and clears cache,
        // while preserving the retired binding briefly for in-flight stopped-state proof.
        let retired_key = cache.lock().unwrap().as_ref().unwrap().0.radio_key();
        now.set(base + Duration::from_secs(23));
        let dispatched = radio_worker_step(
            &mut state,
            &cache,
            &usb,
            || now.get(),
            |_| panic!("no refresh needed"),
            |_| Ok(json!({"ok": true})),
        );
        assert!(dispatched.is_none());
        assert!(!state.visible_before);
        assert!(cache.lock().unwrap().is_none());
        assert!(
            radio_for_connection("city-radio", &usb, &retired_key).is_some(),
            "retired radio binding must remain resolvable briefly for exact connection key"
        );
        assert!(
            radio_for_connection("city-radio", &usb, "wifi-other").is_none(),
            "retired radio binding must not match unrelated connection keys"
        );

        // Verify probe_radio_target_with uses foreground() when visible == true and background() when false.
        let status_json = json!({
            "firmware": "v1",
            "bootId": BOOT,
            "boardDeviceId": BOARD,
            "wifiConnected": true,
            "clockSynchronized": true,
            "httpsSuccesses": 0,
            "httpsFailures": 0
        });
        let make_status = || {
            let mut st: super::super::LanDeviceStatus =
                serde_json::from_value(status_json.clone()).unwrap();
            st.component_target = Some(super::super::ComponentTarget {
                board_device_id: BOARD.into(),
                boot_id: BOOT.into(),
                association: 9,
                capabilities: json!({"widgetComponentAv": "paired-component-av-v1"}),
            });
            Ok(st)
        };
        let _fg = super::super::widget_data::foreground().unwrap();
        assert!(
            probe_radio_target_with(&usb, false, || Some(peer.clone()), |_| make_status()).is_none(),
            "idle probe must yield when foreground lane is held"
        );
        let recovered =
            probe_radio_target_with(&usb, true, || Some(peer.clone()), |_| make_status())
                .expect("visible recovery probe must use foreground() shared read lock");
        assert_eq!(recovered.generation(), 9);
    }
}
