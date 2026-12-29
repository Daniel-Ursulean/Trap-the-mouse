use std::{
    io::ErrorKind,
    sync::mpsc::{self, Receiver, Sender, TryRecvError},
    thread,
    time::Duration,
};

use eframe::egui;
use shared::protocol::{ClientMsg, ServerMsg};
use tungstenite::{Message, connect, stream::MaybeTlsStream};

pub enum NetCommand {
    Send(ClientMsg),
    Disconnect,
}

pub enum NetEvent {
    Connected,
    Message(ServerMsg),
    Disconnected(String),
}

pub struct NetworkClient {
    cmd_tx: Sender<NetCommand>,
    event_rx: Receiver<NetEvent>,
}

impl NetworkClient {
    pub fn connect(url: String, ctx: egui::Context) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (event_tx, event_rx) = mpsc::channel();

        thread::spawn(move || {
            run_connection(url, cmd_rx, event_tx, ctx);
        });

        Self { cmd_tx, event_rx }
    }

    pub fn send(&self, msg: ClientMsg) {
        let _ = self.cmd_tx.send(NetCommand::Send(msg));
    }

    pub fn disconnect(&self) {
        let _ = self.cmd_tx.send(NetCommand::Disconnect);
    }

    pub fn try_recv(&self) -> Option<NetEvent> {
        self.event_rx.try_recv().ok()
    }
}

fn run_connection(
    url: String,
    cmd_rx: Receiver<NetCommand>,
    event_tx: Sender<NetEvent>,
    ctx: egui::Context,
) {
    let (mut socket, _) = match connect(url.as_str()) {
        Ok(pair) => pair,
        Err(err) => {
            let _ = event_tx.send(NetEvent::Disconnected(format!("Connection failed: {err}")));
            ctx.request_repaint();
            return;
        }
    };

    // Short read timeout so this loop stays responsive to outgoing UI commands
    if let MaybeTlsStream::Plain(tcp) = socket.get_mut() {
        let _ = tcp.set_read_timeout(Some(Duration::from_millis(20)));
    }

    let _ = event_tx.send(NetEvent::Connected);
    ctx.request_repaint();

    let mut disconnect_reason = "Disconnected from server".to_string();

    loop {
        // 1. Send any queued commands from the UI thread
        loop {
            match cmd_rx.try_recv() {
                Ok(NetCommand::Send(msg)) => {
                    if let Ok(json) = serde_json::to_string(&msg) {
                        if let Err(err) = socket.send(Message::Text(json.into())) {
                            let _ = event_tx
                                .send(NetEvent::Disconnected(format!("Send error: {err}")));
                            ctx.request_repaint();
                            return;
                        }
                    }
                }
                Ok(NetCommand::Disconnect) => {
                    let _ = socket.close(None);
                    let _ = event_tx.send(NetEvent::Disconnected("Disconnected".into()));
                    ctx.request_repaint();
                    return;
                }
                Err(TryRecvError::Empty) => break,
                // UI closed and dropped cmd_tx — exit quietly
                Err(TryRecvError::Disconnected) => return,
            }
        }

        // 2. Check for incoming messages from the server
        match socket.read() {
            Ok(Message::Text(text)) => {
                if let Ok(server_msg) = serde_json::from_str::<ServerMsg>(&text) {
                    let _ = event_tx.send(NetEvent::Message(server_msg));
                    ctx.request_repaint();
                }
            }
            Ok(Message::Close(_)) => {
                disconnect_reason = "Server closed connection".into();
                break;
            }
            Ok(_) => {}
            Err(tungstenite::Error::Io(e))
                if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
            {
                // Nothing arrived within 20ms — loop back to check outgoing commands
            }
            Err(err) => {
                disconnect_reason = format!("Connection lost: {err}");
                break;
            }
        }
    }

    let _ = event_tx.send(NetEvent::Disconnected(disconnect_reason));
    ctx.request_repaint();
}