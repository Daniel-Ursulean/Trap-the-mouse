use std::{collections::HashMap, sync::Arc};

use axum::{
    Router,
    extract::{
        State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    response::IntoResponse,
    routing::get,
};
use futures_util::{SinkExt, StreamExt};
use rand::Rng;
use shared::{
    game::{BOARD_SIZE, GameState, GameStatus, Pos, Role},
    protocol::{ClientMsg, GameMode, ServerMsg},
};
use tokio::sync::{Mutex, mpsc};

const INITIAL_WALLS: usize = 10;

type Tx = mpsc::UnboundedSender<ServerMsg>;

#[derive(Clone)]
struct AppState {
    rooms: Arc<Mutex<HashMap<String, Room>>>,
}

struct Room {
    mode: GameMode,
    game: GameState,
    trapper: Option<Tx>,
    mouse: Option<Tx>,
}

impl Room {
    fn broadcast(&self, msg: ServerMsg) {
        if let Some(tx) = &self.trapper {
            let _ = tx.send(msg.clone());
        }
        if let Some(tx) = &self.mouse {
            let _ = tx.send(msg);
        }
    }
}

/// Tracks which room and role a single WebSocket connection currently belongs to.
struct Session {
    room_id: String,
    role: Role,
}

#[tokio::main]
async fn main() {
    let state = AppState {
        rooms: Arc::new(Mutex::new(HashMap::new())),
    };

    let app = Router::new()
        .route("/ws", get(ws_handler))
        .with_state(state);

    let addr = "0.0.0.0:3000";
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("failed to bind port 3000");

    println!("trap_the_mouse server listening on ws://{addr}/ws");
    axum::serve(listener, app)
        .await
        .expect("server error");
}

async fn ws_handler(ws: WebSocketUpgrade, State(state): State<AppState>) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, state))
}

async fn handle_socket(socket: WebSocket, state: AppState) {
    println!("Client connected");

    let (mut ws_sender, mut ws_receiver) = socket.split();
    let (tx, mut rx) = mpsc::unbounded_channel::<ServerMsg>();

    // Dedicated writer task: forwards outgoing ServerMsg values over the WebSocket
    let send_task = tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            if let Ok(json) = serde_json::to_string(&msg) {
                if ws_sender.send(Message::Text(json.into())).await.is_err() {
                    break;
                }
            }
        }
    });

    let mut session: Option<Session> = None;

    // Reader loop: processes every incoming message from this client
    while let Some(Ok(msg)) = ws_receiver.next().await {
        match msg {
            Message::Text(text) => match serde_json::from_str::<ClientMsg>(&text) {
                Ok(client_msg) => {
                    handle_message(client_msg, &state, &tx, &mut session).await;
                }
                Err(err) => {
                    let _ = tx.send(ServerMsg::Error {
                        message: format!("Invalid message: {err}"),
                    });
                }
            },
            Message::Close(_) => break,
            _ => {}
        }
    }

    // Clean up if the player disconnects mid-match or while waiting
    {
        let mut rooms = state.rooms.lock().await;
        leave_room_locked(&mut rooms, &mut session);
    }
    send_task.abort();
    println!("Client disconnected");
}

async fn handle_message(
    msg: ClientMsg,
    state: &AppState,
    tx: &Tx,
    session: &mut Option<Session>,
) {
    let mut rooms = state.rooms.lock().await;

    match msg {
        ClientMsg::CreateRoom { mode } => {
            leave_room_locked(&mut rooms, session);

            let room_id = generate_room_id(&rooms);
            let game = generate_initial_game();

            rooms.insert(
                room_id.clone(),
                Room {
                    mode,
                    game: game.clone(),
                    trapper: Some(tx.clone()),
                    mouse: None,
                },
            );
            *session = Some(Session {
                room_id: room_id.clone(),
                role: Role::Trapper,
            });

            match mode {
                GameMode::VsComputer => {
                    println!("Created VsComputer room {room_id}");
                    let _ = tx.send(ServerMsg::GameStarted {
                        role: Role::Trapper,
                        state: game,
                    });
                }
                GameMode::VsPlayer => {
                    println!("Created VsPlayer room {room_id} (waiting for opponent)");
                    let _ = tx.send(ServerMsg::RoomCreated { room_id });
                }
            }
        }

        ClientMsg::JoinRoom { room_id } => {
            let room_id = room_id.trim().to_uppercase();

            if session.as_ref().is_some_and(|s| s.room_id == room_id) {
                let _ = tx.send(ServerMsg::Error {
                    message: "You are already in this room".into(),
                });
                return;
            }

            match rooms.get(&room_id) {
                None => {
                    let _ = tx.send(ServerMsg::Error {
                        message: format!("Room '{room_id}' not found"),
                    });
                    return;
                }
                Some(room) if room.mode != GameMode::VsPlayer => {
                    let _ = tx.send(ServerMsg::Error {
                        message: "Cannot join a single-player room".into(),
                    });
                    return;
                }
                Some(room) if room.mouse.is_some() => {
                    let _ = tx.send(ServerMsg::Error {
                        message: "Room is already full".into(),
                    });
                    return;
                }
                Some(_) => {}
            }

            leave_room_locked(&mut rooms, session);

            if let Some(room) = rooms.get_mut(&room_id) {
                room.mouse = Some(tx.clone());
                *session = Some(Session {
                    room_id: room_id.clone(),
                    role: Role::Mouse,
                });

                if let Some(trapper_tx) = &room.trapper {
                    let _ = trapper_tx.send(ServerMsg::GameStarted {
                        role: Role::Trapper,
                        state: room.game.clone(),
                    });
                }
                let _ = tx.send(ServerMsg::GameStarted {
                    role: Role::Mouse,
                    state: room.game.clone(),
                });
                println!("Player joined room {room_id} — match started");
            }
        }

        ClientMsg::PlaceWall { pos } => {
            let Some(sess) = session.as_ref() else {
                let _ = tx.send(ServerMsg::Error {
                    message: "You are not in a room".into(),
                });
                return;
            };
            if sess.role != Role::Trapper {
                let _ = tx.send(ServerMsg::Error {
                    message: "Only the trapper can place walls".into(),
                });
                return;
            }

            let Some(room) = rooms.get_mut(&sess.room_id) else {
                *session = None;
                let _ = tx.send(ServerMsg::Error {
                    message: "Room no longer exists".into(),
                });
                return;
            };
            if room.mode == GameMode::VsPlayer && room.mouse.is_none() {
                let _ = tx.send(ServerMsg::Error {
                    message: "Waiting for an opponent to join".into(),
                });
                return;
            }

            if let Err(err) = room.game.place_wall(pos) {
                let _ = tx.send(ServerMsg::Error {
                    message: err.to_string(),
                });
                return;
            }

            if let GameStatus::Winner(winner) = room.game.status {
                room.broadcast(ServerMsg::GameOver {
                    winner,
                    state: room.game.clone(),
                });
                return;
            }

            // In VsComputer mode, the server immediately computes and applies the mouse's reply
            if room.mode == GameMode::VsComputer {
                if let Some(next_step) = room.game.shortest_escape_step() {
                    let _ = room.game.move_mouse(next_step);
                }

                if let GameStatus::Winner(winner) = room.game.status {
                    room.broadcast(ServerMsg::GameOver {
                        winner,
                        state: room.game.clone(),
                    });
                    return;
                }
            }

            room.broadcast(ServerMsg::StateUpdated {
                state: room.game.clone(),
            });
        }

        ClientMsg::MoveMouse { pos } => {
            let Some(sess) = session.as_ref() else {
                let _ = tx.send(ServerMsg::Error {
                    message: "You are not in a room".into(),
                });
                return;
            };
            if sess.role != Role::Mouse {
                let _ = tx.send(ServerMsg::Error {
                    message: "Only the mouse can move".into(),
                });
                return;
            }

            let Some(room) = rooms.get_mut(&sess.room_id) else {
                *session = None;
                let _ = tx.send(ServerMsg::Error {
                    message: "Room no longer exists".into(),
                });
                return;
            };

            if let Err(err) = room.game.move_mouse(pos) {
                let _ = tx.send(ServerMsg::Error {
                    message: err.to_string(),
                });
                return;
            }

            if let GameStatus::Winner(winner) = room.game.status {
                room.broadcast(ServerMsg::GameOver {
                    winner,
                    state: room.game.clone(),
                });
            } else {
                room.broadcast(ServerMsg::StateUpdated {
                    state: room.game.clone(),
                });
            }
        }

        ClientMsg::LeaveRoom => {
            leave_room_locked(&mut rooms, session);
        }
        ClientMsg::ListRooms => {
            let mut open_rooms: Vec<String> = rooms
                .iter()
                .filter(|(_, room)| {
                    room.mode == GameMode::VsPlayer
                        && room.trapper.is_some()
                        && room.mouse.is_none()
                })
                .map(|(id, _)| id.clone())
                .collect();
            open_rooms.sort();
            let _ = tx.send(ServerMsg::RoomList { rooms: open_rooms });
        }
    }
}

fn leave_room_locked(rooms: &mut HashMap<String, Room>, session: &mut Option<Session>) {
    let Some(sess) = session.take() else {
        return;
    };

    if let Some(mut room) = rooms.remove(&sess.room_id) {
        let other = match sess.role {
            Role::Trapper => room.mouse.take(),
            Role::Mouse => room.trapper.take(),
        };
        if let Some(other_tx) = other {
            let _ = other_tx.send(ServerMsg::OpponentDisconnected);
        }
        println!("Closed room {}", sess.room_id);
    }
}

// Keep RNG helpers synchronous so ThreadRng is never held across an .await
fn generate_room_id(rooms: &HashMap<String, Room>) -> String {
    const CHARS: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut rng = rand::rng();

    loop {
        let id: String = (0..4)
            .map(|_| CHARS[rng.random_range(0..CHARS.len())] as char)
            .collect();
        if !rooms.contains_key(&id) {
            return id;
        }
    }
}

fn generate_initial_game() -> GameState {
    let mut rng = rand::rng();
    let center = Pos {
        row: BOARD_SIZE / 2,
        col: BOARD_SIZE / 2,
    };

    loop {
        let mut walls = Vec::with_capacity(INITIAL_WALLS);
        while walls.len() < INITIAL_WALLS {
            let pos = Pos {
                row: rng.random_range(0..BOARD_SIZE),
                col: rng.random_range(0..BOARD_SIZE),
            };
            if pos != center && !walls.contains(&pos) {
                walls.push(pos);
            }
        }

        let game = GameState::new(&walls);
        if game.status == GameStatus::Playing {
            return game;
        }
    }
}