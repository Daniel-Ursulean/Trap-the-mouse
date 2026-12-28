use serde::{Deserialize, Serialize};

use crate::game::{GameState, Pos, Role};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GameMode {
    VsPlayer,
    VsComputer,
}

/// Messages sent from the client GUI to the server.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ClientMsg {
    CreateRoom { mode: GameMode },
    JoinRoom { room_id: String },
    PlaceWall { pos: Pos },
    MoveMouse { pos: Pos },
    LeaveRoom,
}

/// Messages sent from the server to a client.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ServerMsg {
    RoomCreated { room_id: String },
    GameStarted { role: Role, state: GameState },
    StateUpdated { state: GameState },
    GameOver { winner: Role, state: GameState },
    OpponentDisconnected,
    Error { message: String },
}