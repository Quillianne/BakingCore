//! Opens the game's two sockets and plays a match on them.

use std::{io, net::SocketAddr, sync::Arc, time::Duration};

use bakingcore_protocol::{
    Command, DEFAULT_TCP_PORT, DEFAULT_WEBSOCKET_PORT, DataEncoding, FrameDecoder,
    MAX_PACKET_SEND_RATE, RawMessage, recording::RecordedMessage,
};
use futures_util::{SinkExt, StreamExt};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::{broadcast, mpsc, oneshot},
    task::{JoinHandle, JoinSet},
    time::{Instant, MissedTickBehavior, interval, sleep, timeout},
};
use tokio_tungstenite::{accept_async, tungstenite::Message as Frame};

use crate::{
    scenario::{InvalidScenario, Scenario},
    world::{Output, World},
};

/// Time spent in the menus between two matches.
const MENUS: Duration = Duration::from_secs(4);
/// Messages kept for a client that reads slowly, before it is dropped.
const CLIENT_BACKLOG: usize = 16 * 1024;
const FAREWELL: Duration = Duration::from_secs(5);

/// What the simulator plays.
#[derive(Debug, Clone)]
pub enum Program {
    Scenario(Scenario),
    Recording(Vec<RecordedMessage>),
}

#[derive(Debug, Clone)]
pub struct Options {
    /// Zero picks a free port.
    pub tcp_port: u16,
    /// Zero picks a free port.
    pub websocket_port: u16,
    /// States per second, like `PacketSendRate`. Recordings keep their own.
    pub packet_rate: u32,
    /// How fast time passes. `1.0` is the normal speed.
    pub speed: f64,
    pub encoding: DataEncoding,
    /// Begin again after the end.
    pub repeat: bool,
    /// Begin only once someone is connected.
    pub wait_for_client: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            tcp_port: DEFAULT_TCP_PORT,
            websocket_port: DEFAULT_WEBSOCKET_PORT,
            packet_rate: 30,
            speed: 1.0,
            encoding: DataEncoding::default(),
            repeat: false,
            wait_for_client: false,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error("port {port} is not available, maybe because Rocket League is running: {source}")]
    Port { port: u16, source: io::Error },
    #[error("the speed must be greater than zero")]
    Speed,
    #[error("the packet rate must be between 1 and {MAX_PACKET_SEND_RATE}")]
    PacketRate,
    #[error(transparent)]
    Scenario(#[from] InvalidScenario),
}

/// A running simulator. It stops when dropped.
pub struct Simulator {
    tcp_port: u16,
    websocket_port: u16,
    task: JoinHandle<()>,
}

impl Simulator {
    pub async fn start(program: Program, options: Options) -> Result<Self, StartError> {
        if !(options.speed.is_finite() && options.speed > 0.0) {
            return Err(StartError::Speed);
        }
        if !(1..=MAX_PACKET_SEND_RATE).contains(&options.packet_rate) {
            return Err(StartError::PacketRate);
        }
        if let Program::Scenario(scenario) = &program {
            scenario.validate()?;
        }

        let sockets = Sockets::open(options.tcp_port, options.websocket_port).await?;
        let (tcp_port, websocket_port) = (sockets.tcp_port, sockets.websocket_port);
        let task = tokio::spawn(run(program, options, sockets));
        Ok(Self {
            tcp_port,
            websocket_port,
            task,
        })
    }

    pub fn tcp_port(&self) -> u16 {
        self.tcp_port
    }

    pub fn websocket_port(&self) -> u16 {
        self.websocket_port
    }

    /// Waits for the program to end. Never returns if it repeats.
    pub async fn finished(mut self) {
        let _ = (&mut self.task).await;
    }
}

impl Drop for Simulator {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// The listening sockets and everyone connected to them.
struct Sockets {
    tcp_port: u16,
    websocket_port: u16,
    messages: broadcast::Sender<Arc<str>>,
    commands: mpsc::Receiver<Command>,
    /// Accepts clients. Dropping it hangs up on all of them.
    acceptor: JoinSet<()>,
    /// Dropping it stops accepting clients, and leaves those connected.
    open: oneshot::Sender<()>,
}

impl Sockets {
    async fn open(tcp_port: u16, websocket_port: u16) -> Result<Self, StartError> {
        let (tcp, tcp_port) = listen(tcp_port).await?;
        let (websocket, websocket_port) = listen(websocket_port).await?;
        let (messages, _) = broadcast::channel(CLIENT_BACKLOG);
        let (command_sender, commands) = mpsc::channel(32);
        let (open, closing) = oneshot::channel();
        let mut acceptor = JoinSet::new();
        acceptor.spawn(accept(
            tcp,
            websocket,
            messages.downgrade(),
            command_sender,
            closing,
        ));
        Ok(Self {
            tcp_port,
            websocket_port,
            messages,
            commands,
            acceptor,
            open,
        })
    }

    async fn has_client(&self) {
        while self.messages.receiver_count() == 0 {
            sleep(Duration::from_millis(5)).await;
        }
    }

    fn send(&self, message: &RawMessage, encoding: DataEncoding) {
        // Fails when nobody is connected, which is fine.
        let _ = self.messages.send(message.encode(encoding).into());
    }

    /// Lets clients receive what is left before hanging up.
    async fn close(mut self) {
        drop(self.messages);
        drop(self.open);
        let _ = timeout(FAREWELL, self.acceptor.join_next()).await;
    }
}

async fn listen(port: u16) -> Result<(TcpListener, u16), StartError> {
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    let bind = async {
        let listener = TcpListener::bind(address).await?;
        let port = listener.local_addr()?.port();
        Ok((listener, port))
    };
    bind.await
        .map_err(|source| StartError::Port { port, source })
}

async fn accept(
    tcp: TcpListener,
    websocket: TcpListener,
    messages: broadcast::WeakSender<Arc<str>>,
    commands: mpsc::Sender<Command>,
    mut closing: oneshot::Receiver<()>,
) {
    let mut clients = JoinSet::new();
    loop {
        tokio::select! {
            Ok((stream, _)) = tcp.accept() => {
                let Some(messages) = messages.upgrade() else { break };
                clients.spawn(serve_tcp(stream, messages.subscribe(), commands.clone()));
            }
            Ok((stream, _)) = websocket.accept() => {
                clients.spawn(serve_websocket(stream, messages.clone(), commands.clone()));
            }
            _ = &mut closing => break,
        }
    }
    while clients.join_next().await.is_some() {}
}

async fn serve_tcp(
    stream: TcpStream,
    mut messages: broadcast::Receiver<Arc<str>>,
    commands: mpsc::Sender<Command>,
) {
    let _ = stream.set_nodelay(true);
    let (mut reader, mut writer) = stream.into_split();
    let mut decoder = FrameDecoder::new();
    let mut buffer = Vec::with_capacity(4096);
    loop {
        tokio::select! {
            message = messages.recv() => match message {
                Ok(message) if writer.write_all(message.as_bytes()).await.is_ok() => {}
                _ => break,
            },
            read = reader.read_buf(&mut buffer) => {
                if !matches!(read, Ok(length) if length > 0) {
                    break;
                }
                decoder.push(&buffer);
                buffer.clear();
                while let Some(frame) = decoder.next_frame() {
                    receive(&frame, &commands).await;
                }
            }
        }
    }
    let _ = writer.shutdown().await;
}

async fn serve_websocket(
    stream: TcpStream,
    messages: broadcast::WeakSender<Arc<str>>,
    commands: mpsc::Sender<Command>,
) {
    let _ = stream.set_nodelay(true);
    let Ok(mut socket) = accept_async(stream).await else {
        return;
    };
    // Only now is the client ready, so that it misses nothing from here on.
    let Some(mut messages) = messages.upgrade().map(|messages| messages.subscribe()) else {
        return;
    };
    loop {
        tokio::select! {
            message = messages.recv() => match message {
                Ok(message) if socket.send(Frame::text(&*message)).await.is_ok() => {}
                _ => break,
            },
            frame = socket.next() => match frame {
                Some(Ok(Frame::Text(text))) => receive(text.as_bytes(), &commands).await,
                Some(Ok(Frame::Close(_)) | Err(_)) | None => break,
                Some(Ok(_)) => {}
            }
        }
    }
    let _ = socket.close(None).await;
}

async fn receive(frame: &[u8], commands: &mpsc::Sender<Command>) {
    match Command::parse(frame) {
        Ok(command) => {
            tracing::info!(?command, "command received");
            let _ = commands.send(command).await;
        }
        Err(error) => tracing::warn!(%error, "this is not a command"),
    }
}

async fn run(program: Program, options: Options, mut sockets: Sockets) {
    if options.wait_for_client {
        sockets.has_client().await;
    }
    let mut round = 0;
    loop {
        let ended = match &program {
            Program::Scenario(scenario) => {
                play_scenario(scenario, round, &options, &mut sockets).await
            }
            Program::Recording(messages) => {
                play_recording(messages, &options, &mut sockets).await;
                Ok(())
            }
        };
        if let Err(error) = ended {
            tracing::error!(%error, "the simulator stopped");
            return;
        }
        if !options.repeat {
            return sockets.close().await;
        }
        round += 1;
        sleep(MENUS.div_f64(options.speed)).await;
    }
}

async fn play_scenario(
    scenario: &Scenario,
    round: u64,
    options: &Options,
    sockets: &mut Sockets,
) -> Result<(), StartError> {
    let mut world = World::new(scenario, round);
    let period = Duration::from_secs(1) / options.packet_rate;
    let step = period.as_secs_f64() * options.speed;
    let mut ticks = interval(period);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);

    loop {
        tokio::select! {
            _ = ticks.tick() => world.advance(step),
            Some(command) = sockets.commands.recv() => world.command(&command),
        }

        let mut outage = None;
        for output in world.take_output() {
            match output {
                Output::Message(message) => sockets.send(&message.to_raw(), options.encoding),
                Output::Disconnect(duration) => outage = Some(duration),
            }
        }
        if let Some(duration) = outage {
            suffer_outage(duration, options, sockets).await?;
            // The match went on, and nobody was there to hear about it.
            world.advance(duration.as_secs_f64());
            world.take_output();
        }

        match world.state() {
            Some(state) => sockets.send(&state.to_raw(), options.encoding),
            None => return Ok(()),
        }
    }
}

/// Closes the sockets as if the game had crashed, then opens them again.
async fn suffer_outage(
    duration: Duration,
    options: &Options,
    sockets: &mut Sockets,
) -> Result<(), StartError> {
    let (tcp_port, websocket_port) = (sockets.tcp_port, sockets.websocket_port);
    sockets.acceptor.shutdown().await;
    sleep(duration.div_f64(options.speed)).await;
    *sockets = Sockets::open(tcp_port, websocket_port).await?;
    Ok(())
}

async fn play_recording(messages: &[RecordedMessage], options: &Options, sockets: &mut Sockets) {
    let start = Instant::now();
    for recorded in messages {
        let at = start + Duration::from_millis(recorded.at_ms).div_f64(options.speed);
        loop {
            tokio::select! {
                () = tokio::time::sleep_until(at) => break,
                // What happens is already written, so commands change nothing.
                Some(_) = sockets.commands.recv() => {}
            }
        }
        sockets.send(&recorded.message, options.encoding);
    }
}
