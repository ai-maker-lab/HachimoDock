//! The desktop owns the two managed loopback sockets. Node receives only
//! bounded adapter calls on private stdio. Independent CLI and legacy script
//! launchers keep their existing socket ownership and capability files.
mod http;
mod local;
pub(crate) use local::{request, request_for};
mod pipe;
mod recovery;
mod revisions;
use crate::{
    bridge_capability::managed::Bootstrap,
    bridge_runtime::{Instance, Ports},
};
use hachimi_agent::Window;
use pipe::Exchange;
pub(crate) use recovery::{cancel_recovery, exiting, shutdown, supervise, Ticket};
use std::{
    io,
    net::{Ipv4Addr, TcpListener},
    process::Child,
    sync::{Arc, Mutex},
    thread,
};

pub(crate) struct Listeners {
    hook: TcpListener,
    bus: TcpListener,
}

impl Listeners {
    pub(crate) fn bind(ports: Ports) -> io::Result<Self> {
        let bind = |port| -> io::Result<TcpListener> {
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
            listener.set_nonblocking(true)?;
            Ok(listener)
        };
        Ok(Self {
            hook: bind(ports.hook)?,
            bus: bind(ports.bus)?,
        })
    }

    fn start(self, child: &mut Child, auth: Bootstrap) -> io::Result<Running> {
        let instance = Instance {
            pid: child.id(),
            ports: Ports {
                hook: self.hook.local_addr()?.port(),
                bus: self.bus.local_addr()?.port(),
            },
        };
        let input = child.stdin.take().ok_or(io::ErrorKind::BrokenPipe)?;
        let output = child.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let exchange = Exchange::start(auth, input, output)?;
        let owner = exchange.clone();
        let mut closed = owner.subscribe();
        let task = thread::Builder::new()
            .name("agent-http".into())
            .spawn(move || {
                runtime.block_on(async {
                    if *closed.borrow() {
                        return;
                    }
                    tokio::select! {
                        _ = closed.changed()=>(),
                        _ = http::listen(http::Service::Hook,self.hook,owner.clone())=>(),
                        _ = http::listen(http::Service::Bus,self.bus,owner.clone())=>(),
                    }
                });
                owner.shutdown();
            });
        match task {
            Ok(thread) => Ok(Running {
                instance,
                exchange,
                thread: Some(thread),
            }),
            Err(e) => {
                exchange.shutdown();
                Err(e)
            }
        }
    }
}

struct Running {
    instance: Instance,
    exchange: Arc<Exchange>,
    thread: Option<thread::JoinHandle<()>>,
}
impl Drop for Running {
    fn drop(&mut self) {
        self.exchange.shutdown();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

static RUNNING: Mutex<Option<Running>> = Mutex::new(None);

pub(crate) fn install(listeners: Listeners, child: &mut Child, auth: Bootstrap) -> io::Result<()> {
    let mut active = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
    if active.is_some() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    *active = Some(listeners.start(child, auth)?);
    Ok(())
}

pub(crate) fn stop(pid: u32) {
    let mut current = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
    if current.as_ref().is_some_and(|r| r.instance.pid == pid) {
        let old = current.take();
        drop(current);
        drop(old);
    }
}

fn lookup(instance: Instance) -> Option<Arc<Exchange>> {
    let current = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
    current
        .as_ref()
        .filter(|r| r.instance == instance)
        .map(|r| r.exchange.clone())
}

pub(crate) fn is_native(instance: Instance) -> bool {
    lookup(instance).is_some()
}
pub(crate) fn available(instance: Instance) -> bool {
    lookup(instance).is_none_or(|ex| ex.active())
}

// None means an independent legacy listener. A retired native epoch never
// falls back to the previous credential file.
pub(crate) fn read_revision(
    instance: Instance,
    previous: Option<&(String, u64)>,
) -> Option<Option<(String, Window)>> {
    let ex = lookup(instance)?;
    let epoch = ex.auth.epoch();
    let after = previous.filter(|(e, _)| e == epoch).map(|(_, rev)| *rev);
    Some(
        ex.revisions
            .native_window(after)
            .map(|w| (epoch.to_owned(), w)),
    )
}

#[cfg(test)]
mod tests;
