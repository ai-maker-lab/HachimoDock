// Test adapter for the physical writer and DNS. Only the fixture has an address.
use serde_json::{json,Value};
use std::io::{self, BufRead, Write};
use std::sync::{atomic::AtomicBool,Arc};
mod pc_fetch {pub(crate) fn public_ip(ip:std::net::IpAddr)->bool {ip.is_loopback()}}
mod media_dns {
 pub(crate) fn relay_addresses(host:&str,_port:u16,_deadline:std::time::Instant)->Result<Vec<std::net::SocketAddr>,String>{
   if host!="fixture.example"{return Err("unexpected target".into())}
   Ok(vec![std::env::args().nth(1).unwrap().parse().unwrap()])
 }
}
#[derive(Clone)] struct UsbSerialManager;
impl UsbSerialManager {
 fn send_inner(&self,topic:&str,p:&Value,flush:bool,board:Option<&str>,conn:Option<u64>,_:Option<usize>)->Result<(),String>{
   assert_eq!((topic,flush,board,conn),("component/net-reply",true,Some("test"),Some(3)));
   writeln!(io::stdout().lock(),"{}",p).unwrap();io::stdout().flush().unwrap();Ok(())
 }
}
#[path="../../../pc/src-tauri/src/usb_serial/component_relay.rs"] mod component_relay;
fn main(){
 let mut relay=component_relay::Relay::default();let stop=Arc::new(AtomicBool::new(false));
 let nonce="00112233445566778899aabbccddeeff";
 for line in io::stdin().lock().lines(){
   let v:Value=serde_json::from_str(&line.unwrap()).unwrap();
   assert_eq!(v["topic"],json!("component/net"));
   relay.receive(&UsbSerialManager,"test".into(),3,stop.clone(),nonce,&v["payload"]);
 }
}
