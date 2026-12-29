//! Waits for other PCs, on the networks the user chose.

use std::{
    collections::HashMap,
    io,
    net::{IpAddr, SocketAddr},
    sync::Arc,
    time::Duration,
};

use tokio::{
    net::TcpListener,
    sync::Semaphore,
    task::{AbortHandle, JoinSet},
    time::{sleep, timeout},
};

use crate::{connect, discovery::Announcement, link::Shared};

/// Networks come and go, for instance when a VPN starts.
const CHECK_EVERY: Duration = Duration::from_secs(5);
/// Connections that have not said yet who they are.
const MOST_STRANGERS: usize = 16;

struct Open {
    address: SocketAddr,
    /// The port asked for, which may be zero.
    port: u16,
    task: AbortHandle,
}

pub(crate) async fn run(shared: Arc<Shared>) {
    let mut changes = shared.changes();
    // Ends with this function.
    let mut tasks = JoinSet::new();
    let mut open: HashMap<IpAddr, Open> = HashMap::new();
    let strangers = Arc::new(Semaphore::new(MOST_STRANGERS));
    let mut announced = (Vec::new(), String::new());
    let mut _announcement = None;
    loop {
        changes.borrow_and_update();
        let listening = {
            let saved = &shared.lock().saved;
            saved.listening.clone().filter(|_| !saved.paused)
        };
        let port = listening.as_ref().map_or(0, |listening| listening.port);
        let wanted = listening
            .as_ref()
            .map(|listening| listening.network.addresses())
            .unwrap_or_default();
        let mut problem = (listening.is_some() && wanted.is_empty())
            .then(|| "this network is not there at the moment".to_owned());

        open.retain(|address, open| {
            let kept = wanted.contains(address) && open.port == port;
            if !kept {
                open.task.abort();
            }
            kept
        });
        // Lets go of the closed sockets, whose port may be wanted again.
        while tasks.try_join_next().is_some() {}
        for address in wanted {
            if open.contains_key(&address) {
                continue;
            }
            match bind(address, port).await {
                Ok((listener, bound)) => {
                    let accept = accept(Arc::clone(&shared), listener, Arc::clone(&strangers));
                    let task = tasks.spawn(accept);
                    let bound = Open {
                        address: bound,
                        port,
                        task,
                    };
                    open.insert(address, bound);
                }
                Err(error) => problem = Some(format!("{address}, port {port}: {error}")),
            }
        }

        let mut bound: Vec<_> = open.values().map(|open| open.address).collect();
        bound.sort();
        let name = shared.lock().saved.name.clone();
        if announced != (bound.clone(), name.clone()) {
            // Without it, an address can still be typed.
            _announcement = Announcement::start(&shared.identity.id, &name, &bound)
                .inspect_err(|error| tracing::warn!(%error, "this PC is not announced"))
                .ok()
                .flatten();
            announced = (bound.clone(), name);
        }
        let news = {
            let mut state = shared.lock();
            let news = state.bound != bound || state.listen_problem != problem;
            state.bound = bound;
            state.listen_problem = problem;
            news
        };
        if news {
            shared.changed();
        }
        // An error means that the link stopped.
        if let Ok(Err(_)) = timeout(CHECK_EVERY, changes.changed()).await {
            return;
        }
    }
}

async fn bind(address: IpAddr, port: u16) -> io::Result<(TcpListener, SocketAddr)> {
    let listener = TcpListener::bind((address, port)).await?;
    let bound = listener.local_addr()?;
    Ok((listener, bound))
}

async fn accept(shared: Arc<Shared>, listener: TcpListener, strangers: Arc<Semaphore>) {
    loop {
        match listener.accept().await {
            Ok((stream, address)) => {
                // Too many at once: this one can try again.
                if let Ok(permit) = Arc::clone(&strangers).try_acquire_owned() {
                    let answer = connect::answer(Arc::clone(&shared), stream, address, permit);
                    shared.spawn(answer);
                }
            }
            Err(error) => {
                tracing::debug!(%error, "a connection could not be accepted");
                sleep(Duration::from_millis(200)).await;
            }
        }
    }
}
