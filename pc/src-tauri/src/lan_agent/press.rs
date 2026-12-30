//! Authenticated, natively accepted realtime-key delivery. Never log peer secrets or payloads.
use super::{exchange_response, load_peer, query_status, Peer};
use super::press_state::{self, Action, Admission, Token};
use super::realtime::AudioTarget;
use crate::{realtime_chat::{RealtimeChatStartInput, RealtimeChatStatus}, usb_serial::UsbSerialManager};
use std::{sync::{Mutex, OnceLock}, time::{Duration, Instant}};
const MODE: u8 = 16;
#[derive(Clone)]
struct Binding { peer: Peer, board: String, boot: String, owner: [u8;16] }
impl Binding {
    fn same(&self, other:&Self)->bool {self.owner==other.owner && self.boot==other.boot && self.board==other.board && same_peer(&self.peer,&other.peer)}
    fn request(&self, ack:u32)->Vec<u8> {
        let mut body=self.boot.as_bytes().to_vec();body.extend_from_slice(&self.owner);body.extend_from_slice(&ack.to_be_bytes());body
    }
    fn exchange(&self, ack:u32)->Result<Option<press_state::Reply>,String> {
        let bytes=exchange_response(&self.peer,MODE,&self.request(ack),Some(press_state::REPLY_MAX)).map_err(|_|"Wi-Fi 按键确认暂不可用，请重试".to_string())?;
        press_state::decode(&bytes).map_err(|_|"Wi-Fi 按键响应无效".into())
    }
}
fn same_peer(a:&Peer,b:&Peer)->bool {a.address==b.address && a.key.as_ref()==b.key.as_ref()}
#[derive(Default)]
struct Inbox { resolving:Option<Token>, binding:Option<Binding>, admission:Admission }
fn inbox()->&'static Mutex<Inbox> {static INBOX:OnceLock<Mutex<Inbox>>=OnceLock::new();INBOX.get_or_init(Default::default)}
fn current(i:&Inbox,b:&Binding)->bool {i.binding.as_ref().is_some_and(|old|old.same(b))}
fn invalidate() {if let Ok(mut i)=inbox().lock(){*i=Inbox::default();}}

pub(super) struct Poller { next_status:Instant, peer:Option<Peer> }
impl Default for Poller {fn default()->Self{Self{next_status:Instant::now(),peer:None}}}
impl Poller {
    pub(super) fn reset(&mut self) {invalidate();self.peer=None;self.next_status=Instant::now();}
    pub(super) fn tick(&mut self,app:&tauri::AppHandle,usb:&UsbSerialManager,peer:&Peer,pairing:u64)->bool {
        if super::usb_preempts_board(usb, super::known_board_for_peer(peer).as_deref()) {self.reset();return false;}
        if !self.peer.as_ref().is_some_and(|p|same_peer(p,peer)) {self.reset();self.peer=Some(peer.clone());}
        if Instant::now()>=self.next_status {
            let started = Instant::now();
            self.next_status=started+Duration::from_secs(5);
            let status = query_status(peer);
            super::observe_route(usb, pairing, started, status.as_ref().ok());
            let Ok(status)=status else {invalidate();return false;};
            if (status.rtc_key & 3)!=1 || !status.control_trusted || !status.wifi_connected ||
                status.boot_id.len()!=16 || !status.boot_id.bytes().all(|b|b.is_ascii_hexdigit()) || status.board_device_id.len()!=15 {
                invalidate();return false;
            }
            if let Ok(mut i)=inbox().lock() {
                let same=i.binding.as_ref().is_some_and(|b|b.boot==status.boot_id && b.board==status.board_device_id && same_peer(&b.peer,peer));
                if !same {
                    // An opaque UUIDv8 owner asks for the optional scoped key
                    // reply. Older boards keep using the same 36-byte request.
                    let mut owner = *uuid::Uuid::new_v4().as_bytes();
                    owner[6..8].copy_from_slice(&[0x82, 0x4b]);
                    *i=Inbox{binding:Some(Binding{peer:peer.clone(),boot:status.boot_id,board:status.board_device_id,owner}),..Inbox::default()};
                }
            }
        }
        let binding=inbox().lock().ok().and_then(|i|i.binding.clone());
        let Some(binding)=binding else{return false;};
        let began=Instant::now();
        let reply=match binding.exchange(0) {
            Ok(Some(reply))=>reply,
            Ok(None)=>{invalidate();self.next_status=Instant::now();return false;},
            Err(_)=>return false, // Peek failed: no ACK, no device dequeue.
        };
        if super::usb_preempts_board(usb, Some(binding.board.as_str())) {self.reset();return false;}
        let session=crate::realtime_chat::status();
        let active=session.active.then_some((session.board_device_id.as_str(),session.session_id.as_str()));
        let event={
            let Ok(mut i)=inbox().lock() else{return false;};
            if !current(&i,&binding){return false;}
            i.admission.observe(Token{board:binding.board.clone(),boot:binding.boot.clone(),seq:reply.seq},reply,began,active);
            let offer=i.admission.offer.as_ref().map(|(token,_,action)|(token.clone(),matches!(action,Action::Discard)));
            offer.filter(|(key,_)|i.admission.ready(key,Instant::now()) && i.resolving.as_ref()!=Some(key))
                .inspect(|(key,_)|i.resolving=Some(key.clone()))
        };
        // Do not block the LAN poller on local IO, a device slot query or
        // cloud model configuration. Retry unconfirmed ACKs within original TTL.
        if let Some((key,discard))=event {
            let app=app.clone(); let usb=usb.clone();
            tauri::async_runtime::spawn(async move {
                let result=accept(&app,&usb,&key,&binding).await;
                let valid=if let Ok(mut i)=inbox().lock(){
                    let valid=current(&i,&binding)&&i.resolving.as_ref()==Some(&key);
                    if valid { i.resolving=None; }
                    valid
                }else{false};
                if let Err(error)=result {
                    if valid && !discard {crate::realtime_chat::hardware::failure(&app,&key.board,error);}
                }
            });
        }
        true
    }
}

async fn accept(app:&tauri::AppHandle,usb:&UsbSerialManager,key:&Token,binding:&Binding)->Result<(),String>{
    let run=|input:Option<RealtimeChatStartInput>,failed:bool|{
        let app=app.clone();let usb=usb.clone();let key=key.clone();let binding=binding.clone();
        tauri::async_runtime::spawn_blocking(move||{
            if failed {configuration_failed(&usb,&key,&binding)?;Ok(None)}
            else {toggle(&app,&usb,key,&binding,input)}
        })
    };
    if run(None,false).await.map_err(|_|"按键处理异常")??.is_some(){return Ok(());}
    let route=super::widget_data::Route::Wifi{board:key.board.clone(),boot:key.boot.clone()};
    let input=match crate::realtime_chat::hardware::resolve(app,&route).await {
        Ok(input)=>input,
        Err(e)=>{let _=run(None,true).await;return Err(e);}
    };
    run(Some(input),false).await.map_err(|_|"按键处理异常")??;
    Ok(())
}

fn toggle(app:&tauri::AppHandle,usb:&UsbSerialManager,key:Token,origin:&Binding,input:Option<RealtimeChatStartInput>)->Result<Option<RealtimeChatStatus>,String>{
    if super::usb_preempts_board(usb, Some(key.board.as_str())) {return Err("USB 已接管，已忽略旧 Wi-Fi 按键".into());}
    let (binding,pinned)={let i=inbox().lock().map_err(|_|"Wi-Fi 按键状态不可用")?;
        if !current(&i,origin)||!i.admission.ready(&key,Instant::now()){return Err("Wi-Fi 按键已过期或已处理".into());}
        let action=i.admission.offer.as_ref().ok_or("Wi-Fi 按键已过期")?.2.clone();
        (i.binding.clone().ok_or("Wi-Fi 按键连接已变化")?,action)};
    if !load_peer().is_some_and(|p|same_peer(&p,&binding.peer)){return Err("Wi-Fi 配对已变化".into());}
    let status=query_status(&binding.peer).map_err(|_|"无法核验 Wi-Fi 设备身份")?;
    if (status.rtc_key & 3)!=1 || !status.control_trusted || !status.wifi_connected || status.boot_id!=key.boot || status.board_device_id!=key.board {
        return Err("Wi-Fi 设备已重启或由 USB 接管".into());
    }
    let action=match pinned {
        Action::Discard=>Action::Discard,
        Action::Stop(session_id)=>Action::Stop(session_id),
        Action::Start(())=>{
            if status.wireless_realtime_busy!=Some(false){return Err("设备音频已被其他会话使用".into());}
            Action::Start(AudioTarget::from_bound(binding.peer.clone(),status,&key.board,&key.boot)?)
        }
    };
    if input.as_ref().is_some_and(|i|i.board_device_id!=key.board){return Err("按键与形象目标设备不一致".into());}
    {let mut i=inbox().lock().map_err(|_|"Wi-Fi 按键状态不可用")?;
        if !current(&i,&binding)||!i.admission.ready(&key,Instant::now()){return Err("Wi-Fi 按键已过期或已处理".into());}
        if matches!(&action,Action::Start(_)) && input.is_none(){return Ok(None);}
        if !i.admission.claim(&key,Instant::now()){return Err("Wi-Fi 按键已过期或已处理".into());}
    }
    // The native admission owns exactly one token. ACK loss is
    // retryable with the same seq; firmware remembers the ACK within the lease.
    let ack=binding.exchange(key.seq);
    let confirmed=matches!(ack,Ok(Some(reply)) if reply.ack==key.seq);
    let expiry={let mut i=inbox().lock().map_err(|_|"Wi-Fi 按键状态不可用")?;
        if !current(&i,&binding){return Err("连接已变化，未执行旧 Wi-Fi 按键".into());}
        let expiry=i.admission.offer.as_ref().filter(|(old,_,_)|old==&key).map(|(_,until,_)|*until);
        i.admission.finish(&key,confirmed);expiry.ok_or("Wi-Fi 按键已过期")?};
    if !confirmed{return Err("Wi-Fi 按键确认未完成，请重试".into());}
    if Instant::now()>=expiry || super::usb_preempts_board(usb, Some(key.board.as_str())) || !load_peer().is_some_and(|p|same_peer(&p,&binding.peer)) {
        return Err("连接已变化，未执行旧 Wi-Fi 按键".into());
    }
    let current=crate::realtime_chat::status();
    // The ACK reply's context belongs to the *next* head, never this key.
    match action {
        Action::Discard=>Ok(Some(current)),
        _ if !action.accepts_session(current.active.then_some(current.session_id.as_str())) =>
            Err("对话已变化，未执行旧 Wi-Fi 按键".into()),
        Action::Stop(session_id)=>crate::realtime_chat::stop_wifi_bound(&key.board,&key.boot,&session_id).map(Some),
        Action::Start(target)=>{
            let started=crate::realtime_chat::start_wifi_bound(app,input.ok_or("请重新长按开始")?,target);
            if started.as_ref().is_err_and(|e| e == crate::realtime_chat::HOME_REQUIRED) {
                return Ok(Some(crate::realtime_chat::status()));
            }
            if started.is_err() && !crate::realtime_chat::status().active {
                let _=failed_press(usb,&key,&binding,expiry,false);
            }
            started.map(Some)
        },
    }
}

fn configuration_failed(usb:&UsbSerialManager,key:&Token,origin:&Binding)->Result<(),String>{
    if crate::realtime_chat::status().active || super::usb_preempts_board(usb,Some(&key.board))
        || !load_peer().is_some_and(|peer|same_peer(&peer,&origin.peer)) {
        return Err("本次按键无法显示启动提示".into());
    }
    let expiry = {
        let mut i=inbox().lock().map_err(|_|"Wi-Fi 按键状态不可用")?;
        if !current(&i,origin) || !i.admission.offer.as_ref().is_some_and(|(t,_,a)|t==key && matches!(a,Action::Start(_))) ||
            !i.admission.claim(key,Instant::now()){return Err("本次按键已过期".into());}
        // Final disposition of this exact offer. An uncertain hint is never replayed.
        let expiry = i.admission.offer.as_ref().ok_or("本次按键已过期")?.1;
        i.admission.finish(key,true);
        expiry
    };
    failed_press(usb,key,origin,expiry,true)
}

// R374's legacy failure operation writes Agent speech. Confirm the same
// owner and physical key via the normal ACK channel before showing a card.
fn failed_press(usb: &UsbSerialManager, key: &Token, binding: &Binding, expiry: Instant, needs_ack: bool) -> Result<(), String> {
    let live = || Instant::now() < expiry && !crate::realtime_chat::status().active
        && inbox().lock().is_ok_and(|i| current(&i, binding)
            && i.resolving.as_ref() == Some(key) && i.admission.settled == key.seq
            && i.admission.offer.is_none());
    super::runtime_events::failed_press(usb, &binding.peer, &key.board, &key.boot, live, || {
        let reply = binding.exchange(if needs_ack { key.seq } else { 0 })?;
        if !matches!(reply, Some(r) if r.ack == key.seq && r.seq == 0) {
            return Err("Wi-Fi 按键已变化".into());
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::{Read,Write},net::TcpListener};
    use ring::aead;
    use crate::lan_agent::{session_digest,key_from_digest,nonce};
    fn fixture(corrupt:bool)->(Binding,std::thread::JoinHandle<()>) {
        let listener=TcpListener::bind("127.0.0.1:0").unwrap();
        let peer=Peer{address:listener.local_addr().unwrap(),key:zeroize::Zeroizing::new([42;16])};
        let binding=Binding{peer,board:"p4-0123456789ab".into(),boot:"0123456789abcdef".into(),owner:[7;16]};
        let copy=binding.clone();
        let task=std::thread::spawn(move||{
            for ack in if corrupt {vec![0]} else {vec![0,1]} {
                let mut stream=crate::lan_agent::confirmation_tests::accept(&listener);
                let mut client=[0;16];stream.read_exact(&mut client).unwrap();let server=[9;16];stream.write_all(&server).unwrap();
                let mut header=[0;3];stream.read_exact(&mut header).unwrap();assert_eq!(header,[MODE,0,36]);
                let key=key_from_digest(&session_digest(copy.peer.key.as_ref(),&client,&server));
                let mut body=vec![0;52];stream.read_exact(&mut body).unwrap();
                let plain=key.open_in_place(nonce(0),aead::Aad::from(header),&mut body).unwrap();assert_eq!(plain,copy.request(ack));
                let mut response=vec![1,0,0,0,0,0,0,0,0,0,0,0];
                if ack==0 {response[2]=11;response[3]=184;response[7]=1;}else{response[11]=1;}
                key.seal_in_place_append_tag(nonce(1),aead::Aad::from([MODE,0,36,0,12]),&mut response).unwrap();
                if corrupt {*response.last_mut().unwrap()^=1;}
                stream.write_all(&[0,12]).unwrap();stream.write_all(&response).unwrap();
            }
        });(binding,task)
    }
    #[test] fn authenticated_peek_then_exact_ack() {
        let (binding,task)=fixture(false);
        assert_eq!(binding.exchange(0).unwrap().unwrap().seq,1);
        let ack=binding.exchange(1).unwrap().unwrap();assert_eq!(ack.ack,1);assert_eq!(ack.seq,0);task.join().unwrap();
    }
    #[test] fn tampered_authenticated_response_never_delivers() {
        let (binding,task)=fixture(true);assert!(binding.exchange(0).is_err());task.join().unwrap();
    }
}
