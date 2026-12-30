//! Production manager/reader + memory I/O only. No fake mirror of transport
//! policies, device handles, shortened global timeout, dependency or hardware.
use super::*;
use serde_json::{json,Value};
use std::io::{self,Cursor};

const BOARD:&str="owned-board";
const NONCE:&str="0123456789abcdef0123456789abcdef";
#[derive(Clone,Copy)] enum Mode {Ack,Close,Drop,Partial,Nack,UnindexedReady}
struct MemoryWriter {
    pending:Vec<u8>,trace:Arc<Mutex<Vec<Value>>>,waiters:Arc<Mutex<Vec<AssetAckWaiter>>>,mode:Mode,
    raw:Option<(Value,usize)>,raw_bytes:Arc<AtomicUsize>,
}
impl Write for MemoryWriter {
    fn write(&mut self,bytes:&[u8])->io::Result<usize>{
        if matches!(self.mode,Mode::Partial){
            if self.pending.is_empty()&&!bytes.is_empty(){self.pending.push(bytes[0]);self.trace.lock().unwrap().push(json!({"partialBytes":1}));return Ok(1);}
            return Err(io::Error::new(io::ErrorKind::BrokenPipe,"injected partial/unknown transport"));
        }
        if let Some((header,remaining))=&mut self.raw {
            let count=bytes.len().min(*remaining);*remaining-=count;self.raw_bytes.fetch_add(count,Ordering::SeqCst);
            if *remaining==0 {
                let payload=header.clone();self.raw=None;
                if matches!(self.mode,Mode::Close){self.waiters.lock().unwrap().clear();}
                else if matches!(self.mode,Mode::Ack|Mode::Nack){resolve_asset_ack(&self.waiters,"asset/ack",&json!({"transferId":payload["transferId"],"phase":"raw-chunk","path":payload["path"],"index":payload["index"],"ok":!matches!(self.mode,Mode::Nack)}));}
            }
            return Ok(count);
        }
        self.pending.extend_from_slice(bytes);
        while let Some(end)=self.pending.iter().position(|b|*b==b'\n') {
            let bytes=self.pending.drain(..=end).collect::<Vec<_>>();let request:Value=serde_json::from_slice(&bytes).unwrap();
            self.trace.lock().unwrap().push(request.clone());let p=&request["payload"];
            let topic=request["topic"].as_str().unwrap();
            if topic=="asset/raw-chunk" {
                if matches!(self.mode, Mode::UnindexedReady) {
                    resolve_asset_ack(&self.waiters, "asset/ack", &json!({
                        "transferId":p["transferId"], "phase":"raw-ready", "path":p["path"], "ok":true
                    }));
                }
                self.raw=Some((p.clone(),p["size"].as_u64().unwrap() as usize));continue;
            }
            if topic == "asset/begin" && p["progressV1"] == true {
                resolve_asset_ack(&self.waiters, "asset/progress", &json!({
                    "transferId":p["transferId"], "stage":"erasing_raw","elapsedMs":20,
                    "doneBytes":4096,"totalBytes":8192
                }));
            }
            if matches!(self.mode,Mode::Close){self.waiters.lock().unwrap().clear();continue;}
            if matches!(self.mode,Mode::Drop){continue;}
            let phase=topic.strip_prefix("asset/").unwrap();
            let mut reply=json!({"transferId":p["transferId"],"phase":phase,"ok":true});
            if p.get("path").is_some(){reply["path"]=p["path"].clone();}
            if p.get("index").is_some(){reply["index"]=p["index"].clone();}
            resolve_asset_ack(&self.waiters,"asset/ack",&reply);
        }
        Ok(bytes.len())
    }
    fn flush(&mut self)->io::Result<()>{Ok(())}
}
fn connection(manager:&UsbSerialManager,board:&str,generation:u64,mode:Mode,trace:Arc<Mutex<Vec<Value>>>,raw:Arc<AtomicUsize>)->UsbConnection {
    UsbConnection{connection_id:generation,port_name:"memory-only-no-port".into(),baud_rate:115200,
        writer:Box::new(MemoryWriter{pending:vec![],trace,waiters:manager.asset_ack_waiters.clone(),mode,raw:None,raw_bytes:raw}),
        board_device_id:board.into(),runtime:"esp-p4".into(),device_model:"ESP32-P4".into(),firmware:String::new(),build_id:String::new(),git_sha:String::new(),build_dirty:false,
        protocol_schema:7,wire_protocol:String::new(),capabilities:json!({"debugBootId":"0123456789abcdef"}),connected:true,
        cancel_reader:Arc::new(AtomicBool::new(false)),capture_active:Arc::new(AtomicBool::new(false))}
}
fn manager(mode:Mode)->(UsbSerialManager,Arc<Mutex<Vec<Value>>>,Arc<AtomicUsize>){
    let manager=UsbSerialManager::new();let trace=Arc::new(Mutex::new(vec![]));let raw=Arc::new(AtomicUsize::new(0));
    let conn=connection(&manager,BOARD,1,mode,trace.clone(),raw.clone());
    cache_usb_status(&manager.status_snapshot,Some(&conn));
    *manager.connection.lock().unwrap()=Some(conn);
    {let _owner=manager.inbound_owner.lock().unwrap();manager.inbound_owner.publish(1);}(manager,trace,raw)
}
#[test]
fn preparation_progress_is_optional_and_never_replaces_the_terminal_begin_ack() {
    for (mode, opted_in, expected) in [(Mode::Ack, false, true), (Mode::Ack, true, true), (Mode::Close, true, false)] {
        let (manager,trace,_) = manager(mode);
        let seen = Mutex::new(Vec::new());
        let observe = |event: transaction_waiters::AssetPreparation| {
            assert!(manager.asset_ack_waiters.try_lock().is_ok());
            seen.lock().unwrap().push((event.stage,event.percent));
        };
        let result = manager.with_appearance_attempt(BOARD, || {
            manager.send_asset_begin_checked_with_raw_bytes("prepare", 4096, Some(4096),
                if opted_in { Some(&observe) } else { None })
        });
        assert_eq!(result.is_ok(), expected);
        let messages = trace.lock().unwrap();
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0]["payload"].get("progressV1").is_some(), opted_in);
        let observations = seen.into_inner().unwrap();
        if opted_in {
            assert_eq!(observations, [("erasing_raw",Some(50))]);
        } else {
            assert!(observations.is_empty());
        }
        assert!(manager.asset_ack_waiters.lock().unwrap().is_empty());
    }
}
fn frame(topic:&str,payload:Value,guarded:bool)->Vec<u8>{
    let body=serde_json::to_vec(&json!({"topic":topic,"payload":payload})).unwrap();
    let mut bytes=if guarded{format!("!P4C1:{:05}:{:08x}:",body.len(),control_integrity::fingerprint(&body)).into_bytes()}else{vec![]};
    bytes.extend(body);bytes.push(b'\n');bytes
}
fn run_reader<R:BufRead,F:Fn(String,Value)>(manager:&UsbSerialManager,reader:R,callback:F){
    let (cancel,capture)={let conn=manager.connection.lock().unwrap();let c=conn.as_ref().unwrap();(c.cancel_reader.clone(),c.capture_active.clone())};
    manager.read_connected(reader,1,115200,cancel,capture,true,Some(NONCE.into()),callback);
}
#[test]
fn reboot_offer_retires_real_reader_without_delivering_or_downgrading_hello(){
    let (manager,_,_)=manager(Mode::Ack);let seen=Arc::new(Mutex::new(vec![]));
    let old_cancel=manager.connection.lock().unwrap().as_ref().unwrap().cancel_reader.clone();
    let offer=json!({"boardDeviceId":BOARD,"runtime":"esp-p4","capabilities":{"serialControlOffer":control_integrity::ENGINE}});
    let mut bytes=frame("hello",offer,false);bytes.extend(frame("protocol/ack",json!({"ok":true}),false));
    let events=seen.clone();run_reader(&manager,Cursor::new(bytes),move|topic,_|events.lock().unwrap().push(topic));
    assert!(!manager.status().connected);assert!(seen.lock().unwrap().is_empty());
    // A fresh owner/probe has its own nonce, and the SAME production reader
    // accepts only its matching confirmation. No old business message is replayed.
    let nonce="1123456789abcdef0123456789abcdef";
    let hello=json!({"boardDeviceId":BOARD,"runtime":"esp-p4","capabilities":{"serialControlOffer":control_integrity::ENGINE,"serialControlIntegrity":control_integrity::ENGINE,"serialControlNonce":nonce,"debugBootId":"1123456789abcdef"}});
    // Match connect_with_probe_timeout: a verified new connection owns NEW
    // cancellation/capture tokens. Never revive or reuse the retired reader.
    let mut fresh=connection(&manager,BOARD,2,Mode::Ack,Arc::new(Mutex::new(vec![])),Arc::new(AtomicUsize::new(0)));
    apply_hello_payload_to_connection(&mut fresh,&hello);
    let cancel=fresh.cancel_reader.clone();let capture=fresh.capture_active.clone();
    assert!(old_cancel.load(Ordering::Acquire));
    assert!(!Arc::ptr_eq(&old_cancel,&cancel));assert!(!cancel.load(Ordering::Acquire));
    {
        let (_owner,mut slot)=manager.inbound_owner.connection(&manager.connection).unwrap();
        *slot=Some(fresh);manager.inbound_owner.publish(2);
    }
    manager.read_connected(Cursor::new(frame("hello",hello,true)),2,115200,cancel,capture,true,Some(nonce.into()),|topic,_|seen.lock().unwrap().push(topic));
    assert!(old_cancel.load(Ordering::Acquire),"fresh handshake must not revive the old reader");
    assert_eq!(*seen.lock().unwrap(),vec!["hello"]);
}
struct DeferredRead {bytes:Cursor<Vec<u8>>,entered:Option<mpsc::Sender<()>>,release:mpsc::Receiver<()>}
impl Read for DeferredRead {fn read(&mut self,b:&mut [u8])->io::Result<usize>{self.bytes.read(b)}}
impl BufRead for DeferredRead {
    fn fill_buf(&mut self)->io::Result<&[u8]>{if let Some(send)=self.entered.take(){send.send(()).unwrap();self.release.recv().unwrap();}self.bytes.fill_buf()}
    fn consume(&mut self,n:usize){self.bytes.consume(n)}
}
#[test]
fn retired_reader_cannot_deliver_buffered_business_event_or_resolve_waiter(){
    for receipt in [false,true] {
        let (manager,_,_)=manager(Mode::Ack);let old_cancel=manager.connection.lock().unwrap().as_ref().unwrap().cancel_reader.clone();
        let (entered,ready)=mpsc::channel();let (release,wait)=mpsc::channel();let called=Arc::new(AtomicBool::new(false));
        let bytes=if receipt{frame("asset/ack",json!({"transferId":"new-request","phase":"activate","ok":true}),true)}
            else{frame("media/event",json!({"global":true,"operation":"stop"}),false)};
        let worker=manager.clone();let fired=called.clone();let reader=thread::spawn(move||run_reader(&worker,DeferredRead{bytes:Cursor::new(bytes),entered:Some(entered),release:wait},move|_,_|{fired.store(true,Ordering::SeqCst);}));
        ready.recv().unwrap();manager.disconnect();
        {let _owner=manager.inbound_owner.lock().unwrap();*manager.connection.lock().unwrap()=Some(connection(&manager,"new-board",2,Mode::Ack,Arc::new(Mutex::new(vec![])),Arc::new(AtomicUsize::new(0))));manager.inbound_owner.publish(2);}
        let waiter=manager.register_asset_ack_waiter("new-request","activate",None,None).unwrap();
        assert!(old_cancel.load(Ordering::Acquire));release.send(()).unwrap();reader.join().unwrap();
        assert!(matches!(waiter.try_recv(),Err(mpsc::TryRecvError::Empty)));
        assert!(!called.load(Ordering::Acquire));assert_eq!(manager.status().board_device_id,"new-board");assert!(manager.status().connected);
    }
}
#[test]
fn dispatch_and_disconnect_linearize_without_holding_connection_or_waiter_locks(){
    let (manager,_,_)=manager(Mode::Ack);let (entered,ready)=mpsc::channel();let (release,wait)=mpsc::channel();
    let callback_manager=manager.clone();let reader_manager=manager.clone();
    let reader=thread::spawn(move||run_reader(&reader_manager,Cursor::new(frame("media/event",json!({"operation":"stop"}),false)),move|_,_|{
        assert!(callback_manager.connection.try_lock().is_ok());assert!(callback_manager.asset_ack_waiters.try_lock().is_ok());assert!(callback_manager.device_response_waiters.try_lock().is_ok());
        entered.send(()).unwrap();wait.recv().unwrap();
    }));
    ready.recv().unwrap();let replacement=manager.clone();let (done,finish)=mpsc::channel();
    let disconnect=thread::spawn(move||{replacement.disconnect();done.send(()).unwrap();});
    assert!(finish.recv_timeout(Duration::from_millis(20)).is_err());
    release.send(()).unwrap();reader.join().unwrap();finish.recv_timeout(Duration::from_secs(1)).unwrap();disconnect.join().unwrap();assert!(!manager.status().connected);
}
#[test]
fn changed_board_or_generation_gets_no_asset_query_begin_raw_or_cleanup(){
    for changed_board in [false,true]{
        let (manager,original,_)=manager(Mode::Ack);let replacement=Arc::new(Mutex::new(vec![]));let raw=Arc::new(AtomicUsize::new(0));
        let result:Result<(),String>=manager.with_appearance_attempt(BOARD,||{
            {let _owner=manager.inbound_owner.lock()?;*manager.connection.lock().unwrap()=Some(connection(&manager,if changed_board{"new-board"}else{BOARD},2,Mode::Ack,replacement.clone(),raw.clone()));manager.inbound_owner.publish(2);}
            assert!(manager.send_asset_begin_checked("owned",1).is_err());
            assert!(manager.send_asset_raw_chunk_checked("owned","p4/a.h264",b"abc",0).is_err());
            manager.best_effort_asset_abort("owned");
            Err("owner changed".into())
        });
        assert!(result.is_err());assert!(original.lock().unwrap().is_empty());assert!(replacement.lock().unwrap().is_empty());assert_eq!(raw.load(Ordering::Acquire),0);
    }
}
#[test]
fn real_commit_timeout_is_unknown_and_prevents_abort_fallback_and_second_attempt(){
    let (manager,trace,_)=manager(Mode::Drop);
    let result:Result<(),String>=manager.with_appearance_attempt(BOARD,||{
        manager.run_serial_asset_transaction("owned",||{
            manager.send_asset_command_and_wait_timeout("asset/commit",&json!({"transferId":"owned"}),"owned","commit",None,None,Duration::from_millis(10))?;Ok(())
        })
    });
    assert!(result.is_err());assert_eq!(trace.lock().unwrap().len(),1);assert_eq!(trace.lock().unwrap()[0]["topic"],"asset/commit");
    manager.best_effort_asset_abort("owned");
    assert!(manager.with_appearance_attempt(BOARD,||manager.send("asset/begin",&json!({"transferId":"second"}))).is_err());
    assert_eq!(trace.lock().unwrap().len(),1);
    // Read-only follow-up remains possible even while mutations are latched.
    assert!(manager.send("asset/slot-query",&json!({"transferId":"inspect"})).is_ok());assert_eq!(trace.lock().unwrap().len(),2);
}
#[test]
fn unknown_raw_ack_sends_one_header_one_body_no_padding_retry_or_abort(){
    let (manager,trace,raw)=manager(Mode::Close);
    let result=manager.with_appearance_attempt(BOARD,||manager.run_serial_asset_transaction("raw-owned",||manager.send_asset_raw_chunk_checked("raw-owned","p4/a.h264",b"abc",0)));
    assert!(result.is_err());assert_eq!(trace.lock().unwrap().len(),1);assert_eq!(trace.lock().unwrap()[0]["topic"],"asset/raw-chunk");assert_eq!(raw.load(Ordering::Acquire),3);
}
#[test]
fn durable_unknown_survives_manager_and_journal_reopen_and_known_ack_clears_only_its_own_intent(){
    let directory=tempfile::tempdir().unwrap();
    {
        let (mut manager,trace,_)=manager(Mode::Close);manager.appearance_journal=Arc::new(appearance_safety::Journal::open(directory.path()).unwrap());
        assert!(manager.with_appearance_attempt(BOARD,||manager.send_asset_command_and_wait_timeout("asset/activate",&json!({"transferId":"owned"}),"owned","activate",None,None,Duration::from_millis(10))).is_err());
        assert_eq!(trace.lock().unwrap().len(),1);
        let state:Value=serde_json::from_slice(&std::fs::read(directory.path().join("pending-v1.json")).unwrap()).unwrap();
        assert_eq!(state["pending"][0]["board"],BOARD);assert_eq!(state["pending"][0]["generation"],1);assert_eq!(state["pending"][0]["phase"],"asset/activate");assert_eq!(state["pending"][0]["state"],"submitted_unknown");assert_eq!(state["pending"][0]["transferId"],"owned");
    }
    let (mut manager,trace,_)=manager(Mode::Ack);manager.appearance_journal=Arc::new(appearance_safety::Journal::open(directory.path()).unwrap());
    assert!(manager.with_appearance_attempt(BOARD,||manager.send("asset/begin",&json!({"transferId":"owned"}))).is_err());assert!(trace.lock().unwrap().is_empty());
    // A confirmed operation for a DIFFERENT board cannot erase BOARD's latch.
    {let _owner=manager.inbound_owner.lock().unwrap();*manager.connection.lock().unwrap()=Some(connection(&manager,"other-board",2,Mode::Ack,trace.clone(),Arc::new(AtomicUsize::new(0))));manager.inbound_owner.publish(2);}
    manager.with_appearance_attempt("other-board",||manager.send_asset_command_and_wait_timeout("asset/activate",&json!({"transferId":"known"}),"known","activate",None,None,Duration::from_millis(10))).unwrap();
    let state:Value=serde_json::from_slice(&std::fs::read(directory.path().join("pending-v1.json")).unwrap()).unwrap();assert_eq!(state["pending"].as_array().unwrap().len(),1);assert_eq!(state["pending"][0]["board"],BOARD);
}
#[test]
fn journal_failure_prevents_first_device_write_and_partial_send_retains_unknown(){
    let directory=tempfile::tempdir().unwrap();let (mut manager,trace,_)=manager(Mode::Ack);manager.appearance_journal=Arc::new(appearance_safety::Journal::open(directory.path()).unwrap());
    std::fs::remove_file(directory.path().join("pending-v1.json")).unwrap();std::fs::create_dir(directory.path().join("pending-v1.json")).unwrap();
    assert!(manager.with_appearance_attempt(BOARD,||manager.send("asset/begin",&json!({"transferId":"owned"}))).is_err());assert!(trace.lock().unwrap().is_empty());
    let (manager,partial,_)=self::manager(Mode::Partial);
    assert!(manager.with_appearance_attempt(BOARD,||manager.send("asset/begin",&json!({"transferId":"owned"}))).is_err());
    assert_eq!(partial.lock().unwrap().as_slice(),&[json!({"partialBytes":1})]);
    assert!(manager.with_appearance_attempt(BOARD,||Ok(())).is_err());
}

#[test]
fn native_fallback_is_possible_only_before_first_mutation_and_ids_are_bounded(){
    let (manager,trace,_)=manager(Mode::Ack);
    manager.with_appearance_attempt(BOARD,||{
        let before:Option<()>=manager.native_appearance_or_fallback(||Err("native unavailable before submission".into()))?;
        assert!(before.is_none());
        let after:Result<Option<()>,String>=manager.native_appearance_or_fallback(||{
            manager.send_asset_command_and_wait_timeout("asset/activate",&json!({"transferId":"native-owned"}),"native-owned","activate",None,None,Duration::from_millis(10))?;
            Err("lost native outcome".into())
        });
        assert!(after.is_err());
        assert!(manager.send("asset/begin",&json!({"transferId":"fallback"})).is_err());
        Err::<(),_>("native unknown".into())
    }).unwrap_err();
    assert_eq!(trace.lock().unwrap().len(),1);
    let (manager,trace,_)=self::manager(Mode::Ack);
    for id in [Value::Null,json!(""),json!("x".repeat(64)),json!("bad id"),json!("bad\n")]{
        assert!(manager.send("asset/begin",&json!({"transferId":id})).is_err());
    }
    assert!(trace.lock().unwrap().is_empty());
}

struct ChannelRead {rx:mpsc::Receiver<Option<Vec<u8>>>,bytes:Vec<u8>,offset:usize}
impl Read for ChannelRead {
    fn read(&mut self,out:&mut[u8])->io::Result<usize>{let input=self.fill_buf()?;let n=input.len().min(out.len());out[..n].copy_from_slice(&input[..n]);self.consume(n);Ok(n)}
}
impl BufRead for ChannelRead {
    fn fill_buf(&mut self)->io::Result<&[u8]>{
        if self.offset==self.bytes.len(){self.bytes=self.rx.recv().unwrap_or(None).unwrap_or_default();self.offset=0;}
        Ok(&self.bytes[self.offset..])
    }
    fn consume(&mut self,n:usize){self.offset+=n;}
}
struct RawReaderWriter {tx:mpsc::Sender<Option<Vec<u8>>>,pending:Vec<u8>,raw:Option<(Value,usize)>}
impl Write for RawReaderWriter {
    fn write(&mut self,bytes:&[u8])->io::Result<usize>{
        if let Some((p,remaining))=&mut self.raw {
            let count=bytes.len().min(*remaining);*remaining-=count;
            if *remaining==0 {self.tx.send(Some(frame("asset/ack",json!({"transferId":p["transferId"],"path":p["path"],"index":p["index"],"phase":"raw-chunk","ok":true}),true))).unwrap();self.raw=None;}
            return Ok(count);
        }
        self.pending.extend_from_slice(bytes);
        if let Some(end)=self.pending.iter().position(|b|*b==b'\n'){
            let header=self.pending.drain(..=end).collect::<Vec<_>>();let header:Value=serde_json::from_slice(&header).unwrap();assert_eq!(header["topic"],"asset/raw-chunk");let p=header["payload"].clone();
            self.tx.send(Some(frame("asset/ack",json!({"transferId":p["transferId"],"path":p["path"],"index":p["index"],"phase":"raw-ready","ok":true}),true))).unwrap();
            self.raw=Some((p.clone(),p["size"].as_u64().unwrap() as usize));
        }
        Ok(bytes.len())
    }
    fn flush(&mut self)->io::Result<()>{Ok(())}
}
#[test]
fn raw_ready_ack_reader_never_waits_for_the_writer_connection_mutex(){
    let (manager,_,_)=manager(Mode::Ack);let (send,receive)=mpsc::channel();
    {let mut c=manager.connection.lock().unwrap();let c=c.as_mut().unwrap();c.capabilities["transport"]=json!({"rawAssetReadyAck":true});
        c.writer=Box::new(RawReaderWriter{tx:send.clone(),pending:vec![],raw:None});}
    let (cancel,capture)={let c=manager.connection.lock().unwrap();let c=c.as_ref().unwrap();(c.cancel_reader.clone(),c.capture_active.clone())};
    let copy=manager.clone();let reader=thread::spawn(move||copy.read_connected(
        ChannelRead{rx:receive,bytes:vec![],offset:0},1,115200,cancel,capture,true,Some(NONCE.into()),|_,_|{}
    ));
    // The physical stream stays reserved across raw-ready, but neither
    // connection nor dispatch gate may prevent the real RX waiter progressing.
    let result=manager.with_appearance_attempt(BOARD,||manager.send_asset_raw_chunk_checked("owned-raw","p4/a.h264",b"bounded",0));
    send.send(None).unwrap();reader.join().unwrap();assert!(result.is_ok(),"actual RX must progress while the physical stream is reserved");
}

#[test]
fn lifecycle_waiting_for_a_writer_does_not_block_the_reader_that_releases_it(){
    let (manager,_,_)=manager(Mode::Ack);
    let (cancel,capture)={let c=manager.connection.lock().unwrap();let c=c.as_ref().unwrap();(c.cancel_reader.clone(),c.capture_active.clone())};
    let writer=manager.connection.lock().unwrap();let (delivered,receive)=mpsc::channel();
    let copy=manager.clone();let disconnect=thread::spawn(move||copy.disconnect());
    let copy=manager.clone();let reader=thread::spawn(move||copy.read_connected(
        Cursor::new(frame("media/event",json!({"operation":"stop"}),false)),1,115200,cancel,capture,true,Some(NONCE.into()),move|_,_|{delivered.send(()).unwrap();}
    ));
    let received=receive.recv_timeout(Duration::from_secs(1));drop(writer);
    reader.join().unwrap();disconnect.join().unwrap();assert!(received.is_ok(),"lifecycle must release dispatch while waiting for writer mutex");
}

// Freeze a real retired reader immediately before its delayed connected=false
// store. This hook changes no production admission and is thread-local.
thread_local! {static BEFORE_DISCONNECT:std::cell::RefCell<Option<Box<dyn FnOnce()>>>=const{std::cell::RefCell::new(None)};}
pub(super) fn pause_before_disconnect(){BEFORE_DISCONNECT.with(|slot|{if let Some(pause)=slot.borrow_mut().take(){pause();}});}
#[test]
fn phase3_retired_still_connected_object_cannot_send_or_complete_intent(){
    let directory=tempfile::tempdir().unwrap();let (mut manager,trace,raw)=manager(Mode::Ack);
    manager.appearance_journal=Arc::new(appearance_safety::Journal::open(directory.path()).unwrap());
    let (paused,ready)=mpsc::channel();let (release,resume)=mpsc::channel();let mut thread=None;
    let result:Result<(),String>=manager.with_appearance_attempt(BOARD,||{
        manager.send_asset_command_and_wait_timeout("asset/activate",&json!({"transferId":"retired-owned"}),"retired-owned","activate",None,None,Duration::from_millis(10))?;
        let (cancel,capture)={let c=manager.connection.lock().unwrap();let c=c.as_ref().unwrap();(c.cancel_reader.clone(),c.capture_active.clone())};
        let held=manager.connection.lock().unwrap();let copy=manager.clone();
        thread=Some(std::thread::spawn(move||{
            BEFORE_DISCONNECT.with(|slot|*slot.borrow_mut()=Some(Box::new(move||{paused.send(()).unwrap();resume.recv().unwrap();})));
            copy.read_connected(Cursor::new(frame("hello",json!({"boardDeviceId":BOARD,"runtime":"esp-p4","capabilities":{"serialControlOffer":control_integrity::ENGINE}}),false)),1,115200,cancel,capture,true,Some(NONCE.into()),|_,_|panic!("retired offer dispatched"));
        }));
        ready.recv_timeout(Duration::from_secs(1)).unwrap();
        let c=held.as_ref().unwrap();assert!(c.connected);assert_eq!(c.connection_id,1);assert!(c.cancel_reader.load(Ordering::Acquire));assert!(!manager.inbound_owner.is_current(1));drop(held);
        assert!(manager.send_asset_begin_checked("retired-owned",3).is_err());
        assert!(manager.send_asset_raw_chunk_checked("retired-owned","p4/a.h264",b"abc",0).is_err());
        assert!(manager.check_appearance_connection().is_err()); // native frame admission
        assert!(manager.send_owned_notes_control(BOARD,1,"owned-notes","stop").is_err());
        let c=manager.connection.lock().unwrap();assert!(c.as_ref().unwrap().connected);assert_eq!(c.as_ref().unwrap().connection_id,1);
        Ok(()) // final-success admission must ALSO reject; never clear the intent
    });
    release.send(()).unwrap();thread.unwrap().join().unwrap();
    assert!(result.is_err());assert_eq!(trace.lock().unwrap().len(),1);assert_eq!(raw.load(Ordering::Acquire),0);
    let disk:Value=serde_json::from_slice(&std::fs::read(directory.path().join("pending-v1.json")).unwrap()).unwrap();assert_eq!(disk["pending"].as_array().unwrap().len(),1);
}
#[test]
fn phase3_cancel_alone_blocks_appearance_and_owned_notes_with_same_live_generation(){
    let (manager,trace,_)=manager(Mode::Ack);
    let result:Result<(),String>=manager.with_appearance_attempt(BOARD,||{
        {let _lease=manager.inbound_owner.lock()?;manager.connection.lock().unwrap().as_ref().unwrap().cancel_reader.store(true,Ordering::Release);}
        assert!(manager.inbound_owner.is_current(1));assert!(manager.connection.lock().unwrap().as_ref().unwrap().connected);
        assert!(manager.send("asset/begin",&json!({"transferId":"cancel-owned"})).is_err());
        assert!(manager.send_owned_notes_control(BOARD,1,"notes-owned","stop").is_err());
        assert!(manager.check_appearance_connection().is_err());Ok(())
    });
    assert!(result.is_err());assert!(trace.lock().unwrap().is_empty());
}
struct WindowWriter {tx:mpsc::Sender<Option<Vec<u8>>>,pending:Vec<u8>,raw:Option<(Value,usize)>,trace:Arc<Mutex<Vec<Value>>>,body:Arc<Mutex<Vec<u8>>>,event:Option<(String,Value,bool)>}
impl Write for WindowWriter {
    fn write(&mut self,bytes:&[u8])->io::Result<usize>{
        if let Some((p,remaining))=&mut self.raw {
            let n=bytes.len().min(*remaining);self.body.lock().unwrap().extend_from_slice(&bytes[..n]);*remaining-=n;
            if *remaining==0{self.trace.lock().unwrap().push(json!({"kind":"raw-body"}));self.tx.send(Some(frame("asset/ack",json!({"transferId":p["transferId"],"path":p["path"],"index":p["index"],"phase":"raw-chunk","ok":true}),true))).unwrap();self.raw=None;}
            return Ok(n);
        }
        self.pending.extend_from_slice(bytes);
        while let Some(end)=self.pending.iter().position(|b|*b==b'\n'){
            let request:Value=serde_json::from_slice(&self.pending.drain(..=end).collect::<Vec<_>>()).unwrap();self.trace.lock().unwrap().push(request.clone());
            if request["topic"]=="asset/raw-chunk" {
                let p=&request["payload"];self.raw=Some((p.clone(),p["size"].as_u64().unwrap() as usize));
                if let Some((topic,payload,framed))=self.event.take(){self.tx.send(Some(frame(&topic,payload,framed))).unwrap();}
                self.tx.send(Some(frame("asset/ack",json!({"transferId":p["transferId"],"path":p["path"],"index":p["index"],"phase":"raw-ready","ok":true}),true))).unwrap();
            }else{assert_eq!(request["topic"],"audio/control");}
        }
        Ok(bytes.len())
    }
    fn flush(&mut self)->io::Result<()>{Ok(())}
}
thread_local! {
    static AFTER_RAW_READY: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = const { std::cell::RefCell::new(None) };
}
pub(super) fn after_raw_ready() {
    AFTER_RAW_READY.with(|hook| {
        if let Some(retire) = hook.borrow_mut().take() { retire(); }
    });
}

#[test]
fn fast_raw_unindexed_grant_never_writes_body_or_discards_recovery_record() {
    let directory = tempfile::tempdir().unwrap();
    let (mut manager, trace, raw) = manager(Mode::UnindexedReady);
    manager.appearance_journal = Arc::new(appearance_safety::Journal::open(directory.path()).unwrap());
    manager.connection.lock().unwrap().as_mut().unwrap().capabilities["transport"] = json!({
        "rawAssetChunks":true, "rawAssetReadyAck":true, "rawAssetFastControl":true,
        "rawAssetChunkBytes":65536
    });
    let result = manager.with_appearance_attempt(BOARD, || {
        manager.send_asset_raw_chunk_checked("bad-grant", "p4/a.h264", &[3; 16384], 8)
    });
    assert!(result.is_err());
    assert_eq!(trace.lock().unwrap().len(), 1);
    assert_eq!(raw.load(Ordering::Acquire), 0);
    assert!(!manager.status().connected);
    drop(manager);
    let reopened = appearance_safety::Journal::open(directory.path()).unwrap();
    assert!(reopened.reset_required(BOARD).unwrap());
}

#[test]
fn fast_raw_binary_and_tail_survive_real_reader_with_verified_ack_per_chunk() {
    let directory = tempfile::tempdir().unwrap();
    let (mut manager, trace, _) = manager(Mode::Ack);
    manager.appearance_journal = Arc::new(appearance_safety::Journal::open(directory.path()).unwrap());
    let (send, receive) = mpsc::channel();
    let body = Arc::new(Mutex::new(vec![]));
    let (cancel, capture) = {
        let mut slot = manager.connection.lock().unwrap();
        let c = slot.as_mut().unwrap();
        c.baud_rate = P4_UNIFIED_UART_BAUD;
        c.capabilities["transport"] = json!({
            "rawAssetChunks":true, "rawAssetReadyAck":true, "rawAssetFastControl":true,
            "rawAssetChunkBytes":65536
        });
        c.writer = Box::new(WindowWriter {
            tx:send.clone(), pending:vec![], raw:None, trace:trace.clone(), body:body.clone(), event:None,
        });
        (c.cancel_reader.clone(), c.capture_active.clone())
    };
    let size = p4_raw_chunk_size_for_link(&manager.status());
    let input: Vec<u8> = (0..size + 37).map(|n| n as u8).collect();
    let worker = manager.clone();
    let reader = thread::spawn(move || worker.read_connected(
        ChannelRead {rx:receive, bytes:vec![], offset:0}, 1, P4_UNIFIED_UART_BAUD,
        cancel, capture, true, Some(NONCE.into()), |_, _| {}
    ));
    let mut timing = RawChunkTiming::default();
    let result = manager.with_appearance_attempt(BOARD, || {
        for (index, chunk) in input.chunks(size).enumerate() {
            timing.add(manager.send_asset_raw_chunk_checked("fast-pack", "p4/a.h264", chunk, index as u32)?);
            assert!(!manager.appearance_journal.reset_required(BOARD)?);
        }
        Ok(())
    });
    let _ = send.send(None);
    reader.join().unwrap();
    result.unwrap();
    assert_eq!(timing.metadata()["rawBlocks"], 2);
    assert_eq!(*body.lock().unwrap(), input);
    let frames = trace.lock().unwrap();
    assert_eq!(frames.len(), 4);
    for (n, chunk) in input.chunks(size).enumerate() {
        let header = &frames[2*n]["payload"];
        assert_eq!(header["index"], n.to_string());
        assert_eq!(header["size"], chunk.len());
        assert_eq!(header["checksum"], asset_checksum_hex(chunk));
        assert_eq!(frames[2*n+1]["kind"], "raw-body");
    }
}

#[test]
fn phase3_retirement_after_ready_never_writes_the_prepared_raw_body() {
    let directory = tempfile::tempdir().unwrap();
    let (mut manager, trace, _) = manager(Mode::Ack);
    manager.appearance_journal = Arc::new(appearance_safety::Journal::open(directory.path()).unwrap());
    let (send, receive) = mpsc::channel();
    let body = Arc::new(Mutex::new(vec![]));
    let (cancel, capture) = {
        let mut slot = manager.connection.lock().unwrap();
        let c = slot.as_mut().unwrap();
        c.capabilities["transport"] = json!({"rawAssetReadyAck":true});
        c.writer = Box::new(WindowWriter { tx:send, pending:vec![], raw:None, trace:trace.clone(), body:body.clone(), event:None });
        (c.cancel_reader.clone(), c.capture_active.clone())
    };
    let worker = manager.clone();
    let reader = thread::spawn(move || worker.read_connected(
        ChannelRead { rx:receive, bytes:vec![], offset:0 }, 1, 115200, cancel, capture,
        true, Some(NONCE.into()), |_, _| {}
    ));
    // Retire at the writer's receipt of the actual reader ACK. The UI callback
    // runs later and racing it against body submission tests a different ordering.
    let owner = manager.inbound_owner.clone();
    AFTER_RAW_READY.with(|hook| *hook.borrow_mut() = Some(Box::new(move || { owner.retire(1); })));
    let result = manager.with_appearance_attempt(BOARD, || manager.send_asset_raw_chunk_checked(
        "raw-retired", "p4/a.h264", b"prepared-body", 0
    ));
    assert!(result.is_err());
    assert!(AFTER_RAW_READY.with(|hook| hook.borrow().is_none()));
    assert!(manager.connection.lock().unwrap().is_none());
    assert!(!manager.status().connected);
    assert!(body.lock().unwrap().is_empty());
    assert_eq!(trace.lock().unwrap().len(), 1);
    reader.join().unwrap();
}

#[test]
fn phase3_real_notes_stop_and_error_callbacks_leave_raw_stream_contiguous(){
    for error in [false,true]{
        let (manager,trace,_)=manager(Mode::Ack);let id="phase3-owned-notes";
        let (_capture_guard,token)=crate::component_notes::install_owned_capture_for_test(manager.clone(),BOARD,1,id);
        let (send,receive)=mpsc::channel();let body=Arc::new(Mutex::new(vec![]));
        let event=if error{("protocol/ack".to_owned(),json!({"requestTopic":"audio/control","requestId":format!("notes-{token}-start"),"ok":false}),true)}
            else{("app/event".to_owned(),json!({"id":id,"visible":false}),true)};
        {let mut c=manager.connection.lock().unwrap();let c=c.as_mut().unwrap();c.capabilities["transport"]=json!({"rawAssetReadyAck":true});c.writer=Box::new(WindowWriter{tx:send.clone(),pending:vec![],raw:None,trace:trace.clone(),body:body.clone(),event:Some(event)});}
        let (cancel,capture)={let c=manager.connection.lock().unwrap();let c=c.as_ref().unwrap();(c.cancel_reader.clone(),c.capture_active.clone())};
        let (wake,work)=mpsc::channel();let worker=std::thread::spawn(move||{
            work.recv_timeout(Duration::from_secs(2)).unwrap();
            crate::component_notes::drain_control();crate::component_notes::drain_control();
        });
        let reader_manager=manager.clone();let reader=std::thread::spawn(move||reader_manager.read_connected(
            ChannelRead{rx:receive,bytes:vec![],offset:0},1,115200,cancel,capture,true,Some(NONCE.into()),move|topic,payload|{
                if topic=="app/event"{crate::component_notes::stop_recording(id);wake.send(()).unwrap();}
                else if topic=="protocol/ack"{assert!(crate::component_notes::route(&topic,&payload));wake.send(()).unwrap();}
            }
        ));
        let result=manager.with_appearance_attempt(BOARD,||manager.send_asset_raw_chunk_checked("notes-window","p4/a.h264",b"bounded-body",0));
        // Keep the real reader alive until the reserved worker has sent stop;
        // ending it early would correctly retire this generation.
        worker.join().unwrap();send.send(None).unwrap();reader.join().unwrap();
        assert!(result.is_ok());assert_eq!(body.lock().unwrap().as_slice(),b"bounded-body");
        let trace=trace.lock().unwrap();assert_eq!(trace.len(),3);
        assert_eq!(trace[0]["topic"],"asset/raw-chunk");assert_eq!(trace[1]["kind"],"raw-body");
        assert_eq!(trace[2]["topic"],"audio/control");assert_eq!(trace[2]["payload"]["action"],"stop");
        assert_eq!(trace[2]["payload"]["captureOwner"],token);assert_eq!(trace[2]["payload"]["requestId"],format!("notes-{token}-stop"));
    }
}

fn usb_candidate(serial:&str)->UsbDeviceInfo{UsbDeviceInfo{port_name:"memory-candidate".into(),vid:0x1a86,pid:0x55d4,serial_number:serial.into(),manufacturer:String::new(),product:String::new()}}
fn scanned(port: &str) -> UsbDeviceInfo {
    UsbDeviceInfo {port_name: port.into(), ..usb_candidate("owned-serial")}
}
#[test]
fn phase3_missing_ready_or_terminal_ack_blocks_notes_generic_and_probe_across_restart(){
    for ready in [true,false]{
        let directory=tempfile::tempdir().unwrap();let port="/dev/cu.phase3-owned";
        {
            let (mut manager,trace,raw)=manager(Mode::Drop);manager.appearance_journal=Arc::new(appearance_safety::Journal::open(directory.path()).unwrap());
            {let mut c=manager.connection.lock().unwrap();let c=c.as_mut().unwrap();c.port_name=port.into();c.capabilities["transport"]=json!({"rawAssetReadyAck":ready});}
            *manager.last_serial_baud.lock().unwrap()=Some((format!("{port}|1a86|55d4|owned-serial"),115200));
            let cancel = manager.connection.lock().unwrap().as_ref().unwrap().cancel_reader.clone();
            let (_notes,_) = crate::component_notes::install_owned_capture_for_test(manager.clone(),BOARD,1,"raw-unknown-notes");
            let result=manager.with_appearance_attempt(BOARD,||manager.send_asset_raw_chunk_checked("unknown-raw","p4/a.h264",b"bounded",0));
            assert!(result.is_err());assert!(!manager.status().connected);assert!(!manager.inbound_owner.is_current(1));
            assert!(cancel.load(Ordering::Acquire));
            assert!(manager.connection.lock().unwrap().is_none(), "quarantined writer must be closed");
            crate::component_notes::stop_recording("raw-unknown-notes");
            std::thread::spawn(||{crate::component_notes::drain_control();crate::component_notes::drain_control();}).join().unwrap();
            assert!(manager.send("system/heartbeat",&json!({})).is_err());
            assert!(manager.connect_for_auto(&scanned(port),|_,_|panic!("no probe/open/callback permitted")).is_err());
            assert!(manager.connect_for_auto(&scanned("/dev/tty.phase3-owned"),|_,_|panic!("alias must remain quarantined")).is_err());
            assert!(manager.ensure_probe_candidate("/dev/cu.renamed",Some(&usb_candidate("owned-serial"))).is_err());
            assert!(manager.ensure_probe_candidate("/dev/cu.other",Some(&usb_candidate("different-device"))).is_ok());
            assert!(manager.ensure_wire_available("/dev/cu.other",Some("other-board")).is_ok());
            assert_eq!(trace.lock().unwrap().len(),1);assert_eq!(trace.lock().unwrap()[0]["topic"],"asset/raw-chunk");
            assert_eq!(raw.load(Ordering::Acquire),if ready{0}else{7});
            let disk:Value=serde_json::from_slice(&std::fs::read(directory.path().join("pending-v1.json")).unwrap()).unwrap();
            assert_eq!(disk["pending"].as_array().unwrap().len(),1);assert_eq!(disk["quarantines"].as_array().unwrap().len(),1);assert_eq!(disk["quarantines"][0]["port"],port);
        }
        let mut reopened=UsbSerialManager::new();reopened.appearance_journal=Arc::new(appearance_safety::Journal::open(directory.path()).unwrap());
        assert!(reopened.connect_for_auto(&scanned(port),|_,_|panic!("restart cannot erase raw quarantine")).is_err());
        assert!(reopened.ensure_probe_candidate("/dev/cu.renamed",Some(&usb_candidate("owned-serial"))).is_err());
        assert!(reopened.ensure_probe_candidate("/dev/cu.other",Some(&usb_candidate("different-device"))).is_ok());
    }
}
#[test]
fn phase3_exact_terminal_nack_exits_raw_mode_but_never_confirms_the_operation(){
    let directory=tempfile::tempdir().unwrap();let (mut manager,trace,raw)=manager(Mode::Nack);
    manager.appearance_journal=Arc::new(appearance_safety::Journal::open(directory.path()).unwrap());
    let result=manager.with_appearance_attempt(BOARD,||manager.send_asset_raw_chunk_checked("terminal-nack","p4/a.h264",b"bounded",0));
    assert!(result.is_err());assert!(manager.status().connected);assert_eq!(raw.load(Ordering::Acquire),7);
    manager.send("asset/slot-query",&json!({"transferId":"read-only-proof"})).unwrap();assert_eq!(trace.lock().unwrap().len(),2);
    let disk:Value=serde_json::from_slice(&std::fs::read(directory.path().join("pending-v1.json")).unwrap()).unwrap();
    assert!(disk["quarantines"].as_array().unwrap().is_empty());assert_eq!(disk["pending"].as_array().unwrap().len(),1);
    assert!(manager.with_appearance_attempt(BOARD,||Ok(())).is_err());
}
#[test]
fn phase3_legacy_empty_journal_migrates_but_missing_metadata_pending_never_guesses_safe(){
    for pending in [false,true]{
        let directory=tempfile::tempdir().unwrap();let path=directory.path().join("pending-v1.json");
        let rows=if pending{vec![json!({"board":BOARD,"generation":1,"attempt":uuid::Uuid::new_v4().to_string(),"phase":"asset/begin","state":"submitted_unknown","transferId":"old-unknown"})]}else{vec![]};
        let original=serde_json::to_vec(&json!({"pending":rows})).unwrap();std::fs::write(&path,&original).unwrap();
        let (mut manager,trace,_)=manager(Mode::Ack);manager.appearance_journal=Arc::new(appearance_safety::Journal::open(directory.path()).unwrap());
        if pending{
            assert!(manager.connect_for_auto(&scanned("memory-port"),|_,_|panic!("legacy unknown cannot probe")).is_err());
            assert!(manager.ensure_probe_candidate("memory-port",Some(&usb_candidate("unrelated-but-unprovable"))).is_err());
            assert_eq!(std::fs::read(&path).unwrap(),original);assert!(trace.lock().unwrap().is_empty());
        }else{
            manager.with_appearance_attempt(BOARD,||manager.send_asset_command_and_wait_timeout("asset/activate",&json!({"transferId":"new-known"}),"new-known","activate",None,None,Duration::from_millis(10))).unwrap();
            let disk:Value=serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();assert_eq!(disk["schema_version"],2);assert!(disk["pending"].as_array().unwrap().is_empty());assert_eq!(trace.lock().unwrap().len(),1);
        }
    }
}

#[test]
fn phase3_one_quarantined_device_does_not_block_a_verified_different_raw_device(){
    let directory=tempfile::tempdir().unwrap();let (mut manager,_,_)=manager(Mode::Close);
    manager.appearance_journal=Arc::new(appearance_safety::Journal::open(directory.path()).unwrap());
    *manager.last_serial_baud.lock().unwrap()=Some(("memory-only-no-port|1a86|55d4|device-a".into(),115200));
    assert!(manager.with_appearance_attempt(BOARD,||manager.send_asset_raw_chunk_checked("a-unknown","p4/a.h264",b"old",0)).is_err());
    assert!(manager.ensure_probe_candidate("other-port",Some(&usb_candidate("device-b"))).is_ok());
    let trace=Arc::new(Mutex::new(vec![]));let bytes=Arc::new(AtomicUsize::new(0));
    {
        let (_lease,mut slot)=manager.inbound_owner.connection(&manager.connection).unwrap();
        let mut c=connection(&manager,"other-board",2,Mode::Ack,trace.clone(),bytes.clone());c.port_name="other-port".into();
        *slot=Some(c);manager.inbound_owner.publish(2);
    }
    *manager.last_serial_baud.lock().unwrap()=Some(("other-port|1a86|55d4|device-b".into(),115200));
    manager.with_appearance_attempt("other-board",||manager.send_asset_raw_chunk_checked("b-known","p4/a.h264",b"new",0)).unwrap();
    assert_eq!(bytes.load(Ordering::Acquire),3);assert_eq!(trace.lock().unwrap().len(),1);
    let disk:Value=serde_json::from_slice(&std::fs::read(directory.path().join("pending-v1.json")).unwrap()).unwrap();
    assert_eq!(disk["pending"].as_array().unwrap().len(),1);assert_eq!(disk["pending"][0]["board"],BOARD);
    assert_eq!(disk["quarantines"].as_array().unwrap().len(),1);assert_eq!(disk["quarantines"][0]["board"],BOARD);
}

#[test]
fn verified_reset_releases_only_the_exact_raw_gate_and_retains_unknown_after_restart() {
    let directory = tempfile::tempdir().unwrap();
    let (mut manager, trace, _) = manager(Mode::Drop);
    manager.appearance_journal = Arc::new(appearance_safety::Journal::open(directory.path()).unwrap());
    let port = manager.connection.lock().unwrap().as_ref().unwrap().port_name.clone();
    *manager.last_serial_baud.lock().unwrap() = Some((format!("{port}|1a86|55d4|owned-serial"), 115200));
    assert!(manager.with_appearance_attempt(BOARD, || manager.send_asset_raw_chunk_checked(
        "old-raw", "p4/a.h264", b"old", 0)).is_err());
    let journal = &manager.appearance_journal;
    assert!(journal.reset_required(BOARD).unwrap());
    assert!(journal.raw_recovery_target(BOARD, &[usb_candidate("other")]).is_err());
    assert!(journal.raw_recovery_target(BOARD, &[usb_candidate("owned-serial"), usb_candidate("owned-serial")]).is_err());
    let (target, renamed_port) = journal.raw_recovery_target(BOARD, &[usb_candidate("owned-serial")]).unwrap();
    assert_eq!(target.boot_id.as_deref(), Some("0123456789abcdef"));
    assert_eq!(renamed_port, "memory-candidate");
    journal.release_raw_after_reset(&target).unwrap();
    assert!(journal.release_raw_after_reset(&target).is_err());
    assert_eq!(trace.lock().unwrap().len(), 1);
    drop(manager);
    let reopened = appearance_safety::Journal::open(directory.path()).unwrap();
    assert!(!reopened.reset_required(BOARD).unwrap());
    assert!(reopened.needs_observation(BOARD).unwrap());
    let intent = uuid::Uuid::new_v4().to_string();
    assert!(reopened.pending_for_recovery(BOARD, &intent).is_ok());
}

#[test]
fn firmware_ota_owns_background_reconnect_until_validation_returns() {
    let manager = UsbSerialManager::new();
    let ota = manager.firmware_reconnect_guard.lock().unwrap();
    let background = manager.clone();
    let skipped = std::thread::spawn(move || {
        background.connect_for_auto(&scanned("memory-port"), |_, _| panic!("must not connect during OTA"))
    });
    assert!(!skipped.join().unwrap().unwrap());
    drop(ota);
    assert!(manager.firmware_reconnect_guard.try_lock().is_ok());
}

#[test]
fn ota_rebind_reuses_writer_and_requires_new_boot_and_nonce() {
    struct BindWriter(Arc<Mutex<Option<Value>>>);
    impl Write for BindWriter {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            *self.0.lock().unwrap() = Some(serde_json::from_slice(bytes).unwrap());
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> { Ok(()) }
    }

    struct RebootReader {
        pending: Cursor<Vec<u8>>,
        bind: Arc<Mutex<Option<Value>>>,
        answered: bool,
    }
    impl Read for RebootReader {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            let bytes = self.fill_buf()?;
            let size = out.len().min(bytes.len());
            out[..size].copy_from_slice(&bytes[..size]);
            self.consume(size);
            Ok(size)
        }
    }
    impl BufRead for RebootReader {
        fn fill_buf(&mut self) -> io::Result<&[u8]> {
            if self.pending.position() as usize == self.pending.get_ref().len() && !self.answered {
                let binding = self.bind.lock().unwrap();
                let request = binding.as_ref().expect("bind written to original port");
                assert_eq!(request["topic"], "bind");
                let nonce = request["payload"]["serialControl"]["nonce"].as_str().unwrap();
                assert_ne!(nonce, NONCE);
                let hello = |board: &str, boot: &str, nonce: &str| {
                    frame("hello", json!({"boardDeviceId":board,"runtime":"esp-p4","capabilities":{
                        "serialControlOffer":control_integrity::ENGINE,"serialControlIntegrity":control_integrity::ENGINE,
                        "serialControlNonce":nonce,"debugBootId":boot}}), true)
                };
                let mut bytes = frame("protocol/ack",json!({"ok":true}),true);
                bytes.extend(hello(BOARD,"fedcba9876543210",NONCE));
                bytes.extend(hello("other-board","fedcba9876543210",nonce));
                bytes.extend(hello(BOARD,"0123456789abcdef",nonce));
                bytes.extend(hello(BOARD,"fedcba9876543210",nonce));
                self.pending = Cursor::new(bytes);
                self.answered = true;
            }
            self.pending.fill_buf()
        }
        fn consume(&mut self, n: usize) { self.pending.consume(n); }
    }

    for old_nonce in [Some(NONCE), None] {
        let (manager, _, _) = manager(Mode::Ack);
        let bind = Arc::new(Mutex::new(None));
        {
            let mut conn = manager.connection.lock().unwrap();
            let c = conn.as_mut().unwrap();
            c.writer = Box::new(BindWriter(bind.clone()));
            cache_usb_status(&manager.status_snapshot, Some(c));
        }
        manager.next_connection_id.store(1, Ordering::SeqCst);
        manager.ota_serial_rebind.lock().unwrap().original_generation = 1;
        let offer = frame("hello", json!({"boardDeviceId":BOARD,"runtime":"esp-p4","capabilities":{
            "serialControlOffer":control_integrity::ENGINE,"debugBootId":"fedcba9876543210"}}),false);
        let seen = Mutex::new(Vec::new());
        let (cancel, capture) = {
            let conn = manager.connection.lock().unwrap();
            let c = conn.as_ref().unwrap();
            (c.cancel_reader.clone(), c.capture_active.clone())
        };
        manager.read_connected(RebootReader { pending: Cursor::new(offer), bind, answered: false },
            1, 115200, cancel, capture, old_nonce.is_some(), old_nonce.map(str::to_owned), |topic,_| {
            assert!(manager.inbound_owner.is_current(2));
            assert!(!manager.inbound_owner.is_current(1));
            assert_eq!(manager.status().boot_id,"fedcba9876543210");
            seen.lock().unwrap().push(topic);
        });
        assert_eq!(seen.into_inner().unwrap(), vec!["hello"]);
        assert_eq!(manager.ota_serial_rebind.lock().unwrap().rebound_generation, 2);
    }
}

#[test]
fn discovery_rejects_missing_or_replaced_adapter_under_the_same_name() {
    let old = usb_candidate("first");
    assert!(!old.matches_scan(None));
    assert!(!old.matches_scan(Some(&usb_candidate("second"))));
    let mut current = old.clone();
    assert!(old.matches_scan(Some(&current)));
    current.pid ^= 1;
    assert!(!old.matches_scan(Some(&current)));
}

#[test]
fn usb_shutdown_drops_idle_port_without_waiting_for_an_open_or_replaying_data() {
    let (manager, trace, _) = manager(Mode::Ack);
    let guard = manager.connect_guard.lock().unwrap();
    let cancelled = manager.connection.lock().unwrap().as_ref().unwrap().cancel_reader.clone();
    manager.clone().shutdown();
    manager.shutdown();
    assert!(cancelled.load(Ordering::Acquire));
    assert!(!manager.status().connected);
    assert!(!manager.inbound_owner.is_current(1));
    assert!(manager.connection.lock().unwrap().is_none());
    drop(guard);
    assert!(manager.connect_for_auto(&scanned("closed"), |_,_| panic!("no callbacks")).is_err());
    assert!(manager.send("system/heartbeat", &json!({})).is_err());
    assert!(trace.lock().unwrap().is_empty());
}

#[test]
fn only_negotiated_heartbeat_probes_retire_a_confirmed_unresponsive_port() {
    let (manager, trace, _) = manager(Mode::Drop);
    let old = manager.status();
    manager.send_host_heartbeat(&old, 1, true).unwrap();
    assert!(trace.lock().unwrap()[0]["payload"]["requestId"].is_null());
    {
        let mut conn = manager.connection.lock().unwrap();
        let conn = conn.as_mut().unwrap();
        conn.protocol_schema = 7;
        conn.capabilities = json!({
            "debugBootId":"0123456789abcdef", "serialControlOffer":control_integrity::ENGINE,
            "serialControlIntegrity":control_integrity::ENGINE, "serialControlNonce":NONCE,
        });
    }
    let status = manager.status();
    manager.send_host_heartbeat(&status, 2, true).unwrap();
    let id = trace.lock().unwrap()[1]["payload"]["requestId"].clone();
    assert!(id.is_string());
    manager.heartbeat.lock().unwrap().observe_ack(1, &json!({
        "requestId":id, "requestTopic":"system/heartbeat", "ok":true
    }));
    for now in [32_000, 34_000, 36_000] {
        manager.send_host_heartbeat(&status, now, true).unwrap();
        assert!(manager.status().connected);
    }
    manager.send_host_heartbeat(&status, 38_000, true).unwrap();
    assert!(!manager.status().connected);
    let sent = trace.lock().unwrap();
    assert_eq!(sent.len(), 5);
    assert!(sent.iter().all(|frame| frame["topic"] == "system/heartbeat"));
}

#[test]
fn heartbeat_without_first_ack_renews_lease_and_requires_three_real_identity_queries() {
    let (manager, trace, _) = manager(Mode::Drop);
    {
        let mut conn = manager.connection.lock().unwrap();
        let conn = conn.as_mut().unwrap();
        conn.protocol_schema = 7;
        conn.capabilities = json!({
            "debugBootId":"0123456789abcdef", "serialControlOffer":control_integrity::ENGINE,
            "serialControlIntegrity":control_integrity::ENGINE, "serialControlNonce":NONCE,
            "debugEvidenceIdentity": "p4-evidence-identity-v1"
        });
    }
    let status = manager.status();
    for (now, idle) in [(1,true), (32_000,true), (34_000,false), (36_000,true),
                        (38_000,true), (40_000,true)] {
        manager.send_host_heartbeat(&status, now, idle).unwrap();
        assert!(manager.status().connected);
    }
    manager.send_host_heartbeat(&status, 42_000, true).unwrap();
    assert!(!manager.status().connected);
    let sent = trace.lock().unwrap();
    let topics: Vec<_> = sent.iter().map(|frame| frame["topic"].as_str().unwrap()).collect();
    let h = "system/heartbeat";
    let i = "debug/identity";
    assert_eq!(topics, [h, h,i, h, h,i, h,i, h,i]);
    assert!(sent.iter().filter(|f| f["topic"]==i).all(|f| f["payload"]["requestId"].is_string()));
}
