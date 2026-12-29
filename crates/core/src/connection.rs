//! Opens and reads the game's sockets.

use std::{io, time::Duration};

use bakingcore_protocol::{DEFAULT_TCP_PORT, DEFAULT_WEBSOCKET_PORT, FrameDecoder};
use futures_util::{SinkExt, StreamExt};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    time::{sleep, timeout},
};
use tokio_tungstenite::{
    WebSocketStream, client_async,
    tungstenite::{self, Message as Frame},
};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const SEND_TIMEOUT: Duration = Duration::from_secs(3);
/// Left to the WebSocket when only TCP answers.
const SECOND_CHANCE: Duration = Duration::from_secs(1);

/// Where a game listens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameAddress {
    pub host: String,
    /// `None` when the WebSocket is turned off in the game's configuration.
    pub websocket_port: Option<u16>,
    /// `None` when the TCP socket is turned off in the game's configuration.
    pub tcp_port: Option<u16>,
}

impl Default for GameAddress {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".into(),
            websocket_port: Some(DEFAULT_WEBSOCKET_PORT),
            tcp_port: Some(DEFAULT_TCP_PORT),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transport {
    WebSocket,
    Tcp,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum LinkError {
    #[error("no answer in time")]
    Timeout,
    #[error("both sockets are turned off")]
    NoPort,
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    WebSocket(Box<tungstenite::Error>),
}

impl From<tungstenite::Error> for LinkError {
    fn from(error: tungstenite::Error) -> Self {
        Self::WebSocket(Box::new(error))
    }
}

/// An open connection to a game.
pub(crate) struct Link {
    socket: Socket,
    decoder: FrameDecoder,
}

enum Socket {
    WebSocket(Box<WebSocketStream<TcpStream>>),
    Tcp { stream: TcpStream, buffer: Vec<u8> },
}

impl Link {
    /// Tries the WebSocket first, since it marks where messages end, then TCP.
    pub(crate) async fn open(address: &GameAddress) -> Result<Self, LinkError> {
        let mut last_error = LinkError::NoPort;
        if let Some(port) = address.websocket_port {
            match open_websocket(&address.host, port).await {
                Ok(socket) => return Ok(Self::new(socket)),
                Err(error) => last_error = error,
            }
        }
        if let Some(port) = address.tcp_port {
            match open_tcp(&address.host, port).await {
                Ok(stream) => {
                    // The game may be opening its sockets one after the other. TCP
                    // would then be kept until it closes, and nothing says whether
                    // it reads commands there.
                    if let Some(port) = address.websocket_port {
                        sleep(SECOND_CHANCE).await;
                        if let Ok(socket) = open_websocket(&address.host, port).await {
                            return Ok(Self::new(socket));
                        }
                    }
                    return Ok(Self::new(Socket::Tcp {
                        stream,
                        buffer: Vec::with_capacity(64 * 1024),
                    }));
                }
                Err(error) => last_error = error,
            }
        }
        Err(last_error)
    }

    fn new(socket: Socket) -> Self {
        Self {
            socket,
            decoder: FrameDecoder::new(),
        }
    }

    pub(crate) fn transport(&self) -> Transport {
        match self.socket {
            Socket::WebSocket(_) => Transport::WebSocket,
            Socket::Tcp { .. } => Transport::Tcp,
        }
    }

    /// Waits for the next JSON object. Returns `None` when the game hangs up.
    ///
    /// No deadline applies: the game is silent in the menus. Abandoning the
    /// wait loses nothing.
    pub(crate) async fn next(&mut self) -> Result<Option<Vec<u8>>, LinkError> {
        loop {
            if let Some(frame) = self.decoder.next_frame() {
                return Ok(Some(frame));
            }
            match &mut self.socket {
                Socket::WebSocket(socket) => match socket.next().await {
                    Some(Ok(Frame::Text(text))) => self.decoder.push(text.as_bytes()),
                    Some(Ok(Frame::Binary(bytes))) => self.decoder.push(&bytes),
                    Some(Ok(Frame::Close(_))) | None => return Ok(None),
                    Some(Ok(_)) => {}
                    Some(Err(error)) => return Err(error.into()),
                },
                Socket::Tcp { stream, buffer } => {
                    buffer.clear();
                    if stream.read_buf(buffer).await? == 0 {
                        return Ok(None);
                    }
                    self.decoder.push(buffer);
                }
            }
        }
    }

    pub(crate) async fn send(&mut self, text: String) -> Result<(), LinkError> {
        let sending = async {
            match &mut self.socket {
                Socket::WebSocket(socket) => socket.send(Frame::text(text)).await?,
                Socket::Tcp { stream, .. } => stream.write_all(text.as_bytes()).await?,
            }
            Ok(())
        };
        timeout(SEND_TIMEOUT, sending)
            .await
            .unwrap_or(Err(LinkError::Timeout))
    }
}

async fn open_tcp(host: &str, port: u16) -> Result<TcpStream, LinkError> {
    let stream = timeout(CONNECT_TIMEOUT, TcpStream::connect((host, port)))
        .await
        .map_err(|_| LinkError::Timeout)??;
    stream.set_nodelay(true)?;
    Ok(stream)
}

async fn open_websocket(host: &str, port: u16) -> Result<Socket, LinkError> {
    let stream = open_tcp(host, port).await?;
    // An IPv6 address needs brackets in a URL.
    let url = if host.contains(':') {
        format!("ws://[{host}]:{port}/")
    } else {
        format!("ws://{host}:{port}/")
    };
    let (socket, _) = timeout(CONNECT_TIMEOUT, client_async(url, stream))
        .await
        .map_err(|_| LinkError::Timeout)??;
    Ok(Socket::WebSocket(Box::new(socket)))
}

#[cfg(test)]
mod tests {
    use tokio::net::TcpListener;
    use tokio_tungstenite::accept_async;

    use super::*;

    #[tokio::test]
    async fn prefers_a_websocket_that_opens_after_tcp() {
        let tcp = TcpListener::bind("127.0.0.1:0").await.unwrap();
        // Finds a free port, then leaves it closed.
        let late = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = late.local_addr().unwrap().port();
        drop(late);
        let address = GameAddress {
            tcp_port: Some(tcp.local_addr().unwrap().port()),
            websocket_port: Some(port),
            ..GameAddress::default()
        };
        let link = Link::open(&address).await.unwrap();
        assert_eq!(link.transport(), Transport::Tcp);

        let opens = async {
            sleep(SECOND_CHANCE / 2).await;
            let listener = TcpListener::bind(("127.0.0.1", port)).await.unwrap();
            let (stream, _) = listener.accept().await.unwrap();
            accept_async(stream).await.unwrap()
        };
        let (link, _server) = tokio::join!(Link::open(&address), opens);
        assert_eq!(link.unwrap().transport(), Transport::WebSocket);
    }
}
