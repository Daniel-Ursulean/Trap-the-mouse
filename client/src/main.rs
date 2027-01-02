mod network;

use eframe::egui;
use network::{NetEvent, NetworkClient};
use shared::{
    game::{BOARD_SIZE, Cell, GameState, Pos, Role},
    protocol::{ClientMsg, GameMode, ServerMsg},
};

const HEX_RADIUS: f32 = 24.0;
const SQRT_3: f32 = 1.732_050_8;

enum Screen {
    Connect,
    Lobby,
    JoinRoom {
        rooms: Vec<String>,
        loading: bool,
    },
    Waiting {
        room_id: String,
    },
    Playing {
        role: Role,
        state: GameState,
    },
    GameOver {
        role: Option<Role>,
        winner: Role,
        state: GameState,
    },
}

struct TrapMouseApp {
    server_url: String,
    room_code_input: String,
    connecting: bool,
    status_message: Option<String>,
    net: Option<NetworkClient>,
    screen: Screen,
}

impl Default for TrapMouseApp {
    fn default() -> Self {
        Self {
            server_url: "ws://127.0.0.1:3000/ws".into(),
            room_code_input: String::new(),
            connecting: false,
            status_message: None,
            net: None,
            screen: Screen::Connect,
        }
    }
}

impl TrapMouseApp {
    fn new(server_url: String, ctx: egui::Context) -> Self {
        let net = NetworkClient::connect(server_url.clone(), ctx);
        Self {
            server_url,
            room_code_input: String::new(),
            connecting: true,
            status_message: None,
            net: Some(net),
            screen: Screen::Connect,
        }
    }

    fn poll_network(&mut self) {
        let mut events = Vec::new();
        if let Some(net) = &self.net {
            while let Some(event) = net.try_recv() {
                events.push(event);
            }
        }

        for event in events {
            match event {
                NetEvent::Connected => {
                    self.connecting = false;
                    self.status_message = None;
                    self.screen = Screen::Lobby;
                }
                NetEvent::Disconnected(reason) => {
                    self.connecting = false;
                    self.net = None;
                    self.screen = Screen::Connect;
                    self.status_message = Some(reason);
                }
                NetEvent::Message(msg) => self.handle_server_msg(msg),
            }
        }
    }

    fn handle_server_msg(&mut self, msg: ServerMsg) {
        match msg {
            ServerMsg::RoomCreated { room_id } => {
                self.status_message = None;
                self.screen = Screen::Waiting { room_id };
            }
            ServerMsg::GameStarted { role, state } => {
                self.status_message = None;
                self.screen = Screen::Playing { role, state };
            }
            ServerMsg::StateUpdated { state } => {
                if let Screen::Playing { state: current, .. } = &mut self.screen {
                    *current = state;
                    self.status_message = None;
                }
            }
            ServerMsg::GameOver { winner, state } => {
                let role = match self.screen {
                    Screen::Playing { role, .. } => Some(role),
                    Screen::GameOver { role, .. } => role,
                    _ => None,
                };
                self.status_message = None;
                self.screen = Screen::GameOver {
                    role,
                    winner,
                    state,
                };
            }
            ServerMsg::OpponentDisconnected => {
                self.screen = Screen::Lobby;
                self.status_message = Some("Opponent disconnected.".into());
            }
            ServerMsg::Error { message } => {
                self.status_message = Some(message);
            }
            ServerMsg::RoomList { rooms } => {
                if let Screen::JoinRoom {
                    rooms: current,
                    loading,
                } = &mut self.screen
                {
                    *current = rooms;
                    *loading = false;
                }
            }
        }
    }

    fn send(&self, msg: ClientMsg) {
        if let Some(net) = &self.net {
            net.send(msg);
        }
    }

    fn disconnect(&mut self) {
        if let Some(net) = self.net.take() {
            net.disconnect();
        }
        self.connecting = false;
        self.status_message = None;
        self.screen = Screen::Connect;
    }
}

impl eframe::App for TrapMouseApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_network();

        let mut connect_clicked = false;
        let mut disconnect_clicked = false;
        let mut outgoing: Option<ClientMsg> = None;
        let mut next_screen: Option<Screen> = None;
        let mut refresh_rooms = false;

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(12.0);
                ui.heading("Trap The Mouse");
                ui.add_space(8.0);
            });

            if let Some(status) = &self.status_message {
                ui.vertical_centered(|ui| {
                    ui.label(
                        egui::RichText::new(status).color(egui::Color32::from_rgb(220, 90, 90)),
                    );
                });
                ui.add_space(8.0);
            }

            match &self.screen {
                Screen::Connect => {
                    ui.vertical_centered(|ui| {
                        ui.add_space(50.0);
                        if self.connecting {
                            ui.label(format!("Connecting to {}...", self.server_url));
                        } else {
                            ui.label("Server WebSocket URL:");
                            ui.add_space(4.0);
                            ui.add(
                                egui::TextEdit::singleline(&mut self.server_url).desired_width(260.0),
                            );
                            ui.add_space(12.0);
                            if ui.button("Retry").clicked() {
                                connect_clicked = true;
                            }
                        }
                    });
                }

                Screen::Lobby => {
                    let button_size = egui::vec2(200.0, 34.0);
                    ui.vertical_centered(|ui| {
                        ui.add_space(40.0);

                        if ui
                            .add_sized(button_size, egui::Button::new("Play vs computer"))
                            .clicked()
                        {
                            outgoing = Some(ClientMsg::CreateRoom {
                                mode: GameMode::VsComputer,
                            });
                        }
                        ui.add_space(10.0);

                        if ui
                            .add_sized(button_size, egui::Button::new("Create PvP room"))
                            .clicked()
                        {
                            outgoing = Some(ClientMsg::CreateRoom {
                                mode: GameMode::VsPlayer,
                            });
                        }
                        ui.add_space(10.0);

                        if ui
                            .add_sized(button_size, egui::Button::new("Join a room"))
                            .clicked()
                        {
                            outgoing = Some(ClientMsg::ListRooms);
                            next_screen = Some(Screen::JoinRoom {
                                rooms: Vec::new(),
                                loading: true,
                            });
                        }
                        ui.add_space(10.0);

                        if ui
                            .add_sized(button_size, egui::Button::new("Disconnect"))
                            .clicked()
                        {
                            disconnect_clicked = true;
                        }
                    });
                }

                Screen::JoinRoom { rooms, loading } => {
                    let panel_w = 320.0_f32.min(ui.available_width() - 24.0).max(200.0);
                    let left_pad = ((ui.available_width() - panel_w) * 0.5).max(0.0);
                    let input_w = (panel_w - 88.0).max(80.0);
                    let card_w = (panel_w - 24.0).max(160.0);
                    let input_h = ui.spacing().interact_size.y;

                    ui.horizontal(|ui| {
                        ui.add_space(left_pad);
                        ui.vertical(|ui| {
                            ui.set_min_width(panel_w);
                            ui.set_max_width(panel_w);

                            // Join by code
                            ui.label(egui::RichText::new("Join by room code").strong());
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.room_code_input)
                                        .hint_text("e.g. K7M2")
                                        .desired_width(input_w),
                                );
                                if ui
                                    .add_sized([76.0, input_h], egui::Button::new("Join"))
                                    .clicked()
                                {
                                    let code = self.room_code_input.trim().to_uppercase();
                                    if !code.is_empty() {
                                        outgoing = Some(ClientMsg::JoinRoom { room_id: code });
                                    }
                                }
                            });

                            ui.add_space(20.0);
                            ui.separator();
                            ui.add_space(12.0);

                            // Available rooms list
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new("Available rooms").strong());
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.button("Refresh").clicked() {
                                            refresh_rooms = true;
                                            outgoing = Some(ClientMsg::ListRooms);
                                        }
                                    },
                                );
                            });
                            ui.add_space(8.0);

                            if *loading {
                                ui.label("Loading rooms...");
                            } else if rooms.is_empty() {
                                ui.label("No open rooms right now.");
                            } else {
                                egui::ScrollArea::vertical()
                                    .max_height(260.0)
                                    .show(ui, |ui| {
                                        for room_id in rooms {
                                            egui::Frame::group(ui.style()).show(ui, |ui| {
                                                ui.set_width(card_w);
                                                ui.horizontal(|ui| {
                                                    ui.label(
                                                        egui::RichText::new(room_id.as_str())
                                                            .size(16.0)
                                                            .strong(),
                                                    );
                                                    ui.with_layout(
                                                        egui::Layout::right_to_left(
                                                            egui::Align::Center,
                                                        ),
                                                        |ui| {
                                                            if ui.button("Join").clicked() {
                                                                outgoing =
                                                                    Some(ClientMsg::JoinRoom {
                                                                        room_id: room_id.clone(),
                                                                    });
                                                            }
                                                        },
                                                    );
                                                });
                                            });
                                            ui.add_space(6.0);
                                        }
                                    });
                            }

                            ui.add_space(20.0);
                            ui.vertical_centered(|ui| {
                                if ui
                                    .add_sized([140.0, 30.0], egui::Button::new("Back"))
                                    .clicked()
                                {
                                    next_screen = Some(Screen::Lobby);
                                }
                            });
                        });
                    });
                }

                Screen::Waiting { room_id } => {
                    ui.vertical_centered(|ui| {
                        ui.add_space(50.0);
                        ui.label("Waiting for another player to join...");
                        ui.add_space(12.0);
                        ui.label(egui::RichText::new(room_id).size(32.0).strong());
                        ui.add_space(6.0);
                        ui.label("Share this room code with your opponent.");
                        ui.add_space(24.0);

                        if ui.button("Cancel").clicked() {
                            outgoing = Some(ClientMsg::LeaveRoom);
                            next_screen = Some(Screen::Lobby);
                        }
                    });
                }

                Screen::Playing { role, state } => {
                    let role = *role;
                    let your_turn = state.turn == role;
                    let turn_text = match (role, your_turn) {
                        (Role::Trapper, true) => "Your turn — click an empty hex to place a wall.",
                        (Role::Mouse, true) => "Your turn — click an adjacent hex to move.",
                        (Role::Trapper, false) => "Waiting for Mouse to move...",
                        (Role::Mouse, false) => "Waiting for Trapper to place a wall...",
                    };

                    ui.vertical_centered(|ui| {
                        ui.label(format!("You are: {role:?}"));
                        ui.label(egui::RichText::new(turn_text).strong());
                        ui.add_space(12.0);

                        if let Some(pos) = draw_board(ui, state, Some(role), your_turn) {
                            outgoing = Some(match role {
                                Role::Trapper => ClientMsg::PlaceWall { pos },
                                Role::Mouse => ClientMsg::MoveMouse { pos },
                            });
                        }

                        ui.add_space(12.0);
                        if ui.button("Leave Match").clicked() {
                            outgoing = Some(ClientMsg::LeaveRoom);
                            next_screen = Some(Screen::Lobby);
                        }
                    });
                }

                Screen::GameOver {
                    role,
                    winner,
                    state,
                } => {
                    let banner = match role {
                        Some(my_role) if my_role == winner => {
                            format!("You won! ({winner:?})")
                        }
                        Some(_) => format!("You lost! {winner:?} wins."),
                        None => format!("{winner:?} wins!"),
};

                    ui.vertical_centered(|ui| {
                        ui.label(egui::RichText::new(banner).size(22.0).strong());
                        ui.add_space(12.0);

                        draw_board(ui, state, *role, false);

                        ui.add_space(12.0);
                        if ui.button("Back to Lobby").clicked() {
                            outgoing = Some(ClientMsg::LeaveRoom);
                            next_screen = Some(Screen::Lobby);
                        }
                    });
                }
            }
        });

        // Apply actions after UI drawing finishes to keep borrowing simple
        if connect_clicked {
            let url = self.server_url.trim().to_string();
            self.connecting = true;
            self.status_message = None;
            self.net = Some(NetworkClient::connect(url, ctx.clone()));
        }
        if let Some(msg) = outgoing {
            self.send(msg);
        }
        if let Some(screen) = next_screen {
            self.status_message = None;
            self.screen = screen;
        }
        if refresh_rooms {
            if let Screen::JoinRoom { loading, .. } = &mut self.screen {
                *loading = true;
            }
            self.status_message = None;
        }
        if disconnect_clicked {
            self.disconnect();
        }
    }
}

fn draw_board(
    ui: &mut egui::Ui,
    state: &GameState,
    role: Option<Role>,
    interactive: bool,
) -> Option<Pos> {
    let hex_w = SQRT_3 * HEX_RADIUS;
    let board_w = (BOARD_SIZE as f32 + 0.5) * hex_w;
    let board_h = (1.5 * BOARD_SIZE as f32 + 0.5) * HEX_RADIUS;

    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(board_w, board_h), egui::Sense::click());
    let origin = rect.min;
    let painter = ui.painter_at(rect);

    let hovered = if interactive {
        response
            .hover_pos()
            .and_then(|pt| pos_at_point(origin, pt, HEX_RADIUS))
    } else {
        None
    };

    let mouse_neighbors = if interactive && role == Some(Role::Mouse) {
        GameState::neighbors(state.mouse)
    } else {
        Vec::new()
    };

    for row in 0..BOARD_SIZE {
        for col in 0..BOARD_SIZE {
            let pos = Pos { row, col };
            let center = hex_center(origin, row, col, HEX_RADIUS);
            let is_wall = state.cells[row][col] == Cell::Wall;
            let is_mouse = pos == state.mouse;
            let is_hovered = hovered == Some(pos);

            let valid_mouse_step =
                !is_wall && mouse_neighbors.contains(&pos);
            let valid_wall_spot =
                interactive && role == Some(Role::Trapper) && !is_wall && !is_mouse;

            let fill = if is_wall {
                egui::Color32::from_rgb(65, 72, 85)
            } else if valid_mouse_step && is_hovered {
                egui::Color32::from_rgb(245, 190, 95)
            } else if valid_mouse_step {
                egui::Color32::from_rgb(235, 215, 145)
            } else if valid_wall_spot && is_hovered {
                egui::Color32::from_rgb(130, 145, 160)
            } else if GameState::is_border(pos) {
                egui::Color32::from_rgb(190, 218, 165)
            } else {
                egui::Color32::from_rgb(212, 230, 185)
            };

            let stroke_color = if GameState::is_border(pos) {
                egui::Color32::from_rgb(110, 145, 95)
            } else {
                egui::Color32::from_rgb(155, 175, 140)
            };

            let corners = hex_corners(center, HEX_RADIUS * 0.94);
            painter.add(egui::Shape::convex_polygon(
                corners,
                fill,
                egui::Stroke::new(1.5_f32, stroke_color),
            ));

            if is_mouse {
                painter.circle_filled(
                    center,
                    HEX_RADIUS * 0.56,
                    egui::Color32::from_rgb(210, 110, 55),
                );
                painter.text(
                    center,
                    egui::Align2::CENTER_CENTER,
                    "M",
                    egui::FontId::proportional(HEX_RADIUS * 0.72),
                    egui::Color32::WHITE,
                );
            }
        }
    }

    if !interactive || !response.clicked() {
        return None;
    }

    let clicked_pos = response
        .interact_pointer_pos()
        .and_then(|pt| pos_at_point(origin, pt, HEX_RADIUS))?;

    let is_legal = match role {
        Some(Role::Trapper) => {
            state.cells[clicked_pos.row][clicked_pos.col] == Cell::Empty
                && clicked_pos != state.mouse
        }
        Some(Role::Mouse) => {
            state.cells[clicked_pos.row][clicked_pos.col] == Cell::Empty
                && mouse_neighbors.contains(&clicked_pos)
        }
        None => false,
    };

    is_legal.then_some(clicked_pos)
}

fn hex_center(origin: egui::Pos2, row: usize, col: usize, radius: f32) -> egui::Pos2 {
    let hex_w = SQRT_3 * radius;
    let x_offset = if row % 2 == 1 { hex_w * 0.5 } else { 0.0 };
    let x = origin.x + hex_w * 0.5 + col as f32 * hex_w + x_offset;
    let y = origin.y + radius + row as f32 * 1.5 * radius;
    egui::pos2(x, y)
}

fn hex_corners(center: egui::Pos2, radius: f32) -> Vec<egui::Pos2> {
    (0..6)
        .map(|i| {
            let angle = (60.0 * i as f32 - 30.0).to_radians();
            egui::pos2(
                center.x + radius * angle.cos(),
                center.y + radius * angle.sin(),
            )
        })
        .collect()
}

fn pos_at_point(origin: egui::Pos2, point: egui::Pos2, radius: f32) -> Option<Pos> {
    let mut best = None;
    let mut best_dist = radius * 0.92;

    for row in 0..BOARD_SIZE {
        for col in 0..BOARD_SIZE {
            let dist = hex_center(origin, row, col, radius).distance(point);
            if dist < best_dist {
                best_dist = dist;
                best = Some(Pos { row, col });
            }
        }
    }
    best
}

fn main() -> eframe::Result {
    let server_url = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "ws://127.0.0.1:3000/ws".into());

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([620.0, 680.0])
            .with_min_inner_size([520.0, 600.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Trap The Mouse",
        options,
        Box::new(move |cc| Ok(Box::new(TrapMouseApp::new(server_url, cc.egui_ctx.clone())))),
    )
}