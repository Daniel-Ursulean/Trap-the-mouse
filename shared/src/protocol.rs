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
    ListRooms, // <-- add
    PlaceWall { pos: Pos },
    MoveMouse { pos: Pos },
    LeaveRoom,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ServerMsg {
    RoomCreated { room_id: String },
    RoomList { rooms: Vec<String> }, // <-- add
    GameStarted { role: Role, state: GameState },
    StateUpdated { state: GameState },
    GameOver { winner: Role, state: GameState },
    OpponentDisconnected,
    Error { message: String },
}

