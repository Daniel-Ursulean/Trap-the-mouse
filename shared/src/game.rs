use std::collections::VecDeque;
use serde::{Deserialize, Serialize};

pub const BOARD_SIZE: usize = 11;

// Pointy-top hex grid using "odd-r" offset coordinates
// (odd rows are shifted half a hex to the right)
const EVEN_ROW_DIRS: [(isize, isize); 6] = [
    (-1, -1), (-1, 0),
    (0, -1),           (0, 1),
    (1, -1),  (1, 0),
];
const ODD_ROW_DIRS: [(isize, isize); 6] = [
    (-1, 0), (-1, 1),
    (0, -1),          (0, 1),
    (1, 0),  (1, 1),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Pos {
    pub row: usize,
    pub col: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cell {
    Empty,
    Wall,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Role {
    Trapper,
    Mouse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GameStatus {
    Playing,
    Winner(Role),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameState {
    pub cells: [[Cell; BOARD_SIZE]; BOARD_SIZE],
    pub mouse: Pos,
    pub turn: Role,
    pub status: GameStatus,
}

impl GameState {
    pub fn new(initial_walls: &[Pos]) -> Self {
        let mouse = Pos {
            row: BOARD_SIZE / 2,
            col: BOARD_SIZE / 2,
        };
        let mut cells = [[Cell::Empty; BOARD_SIZE]; BOARD_SIZE];

        for &pos in initial_walls {
            if Self::in_bounds(pos) && pos != mouse {
                cells[pos.row][pos.col] = Cell::Wall;
            }
        }

        let mut state = Self {
            cells,
            mouse,
            turn: Role::Trapper,
            status: GameStatus::Playing,
        };

        // Guard against random layouts that trap the mouse on spawn
        if state.shortest_escape_step().is_none() {
            state.status = GameStatus::Winner(Role::Trapper);
        }

        state
    }

    pub fn in_bounds(pos: Pos) -> bool {
        pos.row < BOARD_SIZE && pos.col < BOARD_SIZE
    }

    pub fn is_border(pos: Pos) -> bool {
        pos.row == 0
            || pos.row == BOARD_SIZE - 1
            || pos.col == 0
            || pos.col == BOARD_SIZE - 1
    }

    pub fn neighbors(pos: Pos) -> Vec<Pos> {
        let dirs = if pos.row % 2 == 0 {
            EVEN_ROW_DIRS
        } else {
            ODD_ROW_DIRS
        };

        dirs.into_iter()
            .filter_map(|(dr, dc)| {
                let nr = pos.row as isize + dr;
                let nc = pos.col as isize + dc;
                if nr >= 0 && nr < BOARD_SIZE as isize && nc >= 0 && nc < BOARD_SIZE as isize {
                    Some(Pos {
                        row: nr as usize,
                        col: nc as usize,
                    })
                } else {
                    None
                }
            })
            .collect()
    }

    pub fn place_wall(&mut self, pos: Pos) -> Result<(), &'static str> {
        if self.status != GameStatus::Playing {
            return Err("Game is already over");
        }
        if self.turn != Role::Trapper {
            return Err("Not the trapper's turn");
        }
        if !Self::in_bounds(pos) {
            return Err("Position is out of bounds");
        }
        if pos == self.mouse {
            return Err("Cannot place a wall on the mouse");
        }
        if self.cells[pos.row][pos.col] == Cell::Wall {
            return Err("Cell already has a wall");
        }

        self.cells[pos.row][pos.col] = Cell::Wall;

        // Ends immediately once no path to the edge remains
        if self.shortest_escape_step().is_none() {
            self.status = GameStatus::Winner(Role::Trapper);
        } else {
            self.turn = Role::Mouse;
        }

        Ok(())
    }

    pub fn move_mouse(&mut self, pos: Pos) -> Result<(), &'static str> {
        if self.status != GameStatus::Playing {
            return Err("Game is already over");
        }
        if self.turn != Role::Mouse {
            return Err("Not the mouse's turn");
        }
        if !Self::neighbors(self.mouse).contains(&pos) {
            return Err("Mouse can only move to an adjacent hex");
        }
        if self.cells[pos.row][pos.col] == Cell::Wall {
            return Err("Cannot move onto a wall");
        }

        self.mouse = pos;

        if Self::is_border(pos) {
            self.status = GameStatus::Winner(Role::Mouse);
        } else {
            self.turn = Role::Trapper;
        }

        Ok(())
    }

    /// Runs BFS from the mouse to any border hex over empty cells.
    /// Returns the first adjacent step on a shortest escape path,
    /// or `None` if the mouse can no longer reach the edge.
    pub fn shortest_escape_step(&self) -> Option<Pos> {
        if Self::is_border(self.mouse) {
            return None;
        }

        let mut queue = VecDeque::new();
        let mut visited = [[false; BOARD_SIZE]; BOARD_SIZE];
        let mut first_step = [[None; BOARD_SIZE]; BOARD_SIZE];

        visited[self.mouse.row][self.mouse.col] = true;

        for next in Self::neighbors(self.mouse) {
            if self.cells[next.row][next.col] == Cell::Empty {
                visited[next.row][next.col] = true;
                first_step[next.row][next.col] = Some(next);
                queue.push_back(next);
            }
        }

        while let Some(cur) = queue.pop_front() {
            if Self::is_border(cur) {
                return first_step[cur.row][cur.col];
            }

            for next in Self::neighbors(cur) {
                if !visited[next.row][next.col] && self.cells[next.row][next.col] == Cell::Empty {
                    visited[next.row][next.col] = true;
                    first_step[next.row][next.col] = first_step[cur.row][cur.col];
                    queue.push_back(next);
                }
            }
        }

        None
    }
}

/* 
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_neighbors_are_symmetric() {
        for r in 0..BOARD_SIZE {
            for c in 0..BOARD_SIZE {
                let p = Pos { row: r, col: c };
                for n in GameState::neighbors(p) {
                    assert!(
                        GameState::neighbors(n).contains(&p),
                        "{n:?} did not list {p:?} back as a neighbor"
                    );
                }
            }
        }
    }

    #[test]
    fn bfs_finds_single_gap_then_trapper_wins() {
        let walls = [
            Pos { row: 4, col: 5 },
            Pos { row: 4, col: 6 },
            Pos { row: 5, col: 4 },
            Pos { row: 5, col: 6 },
            Pos { row: 6, col: 5 },
        ];
        let mut game = GameState::new(&walls);

        let gap = Pos { row: 6, col: 6 };
        assert_eq!(game.shortest_escape_step(), Some(gap));
        assert_eq!(game.status, GameStatus::Playing);

        game.place_wall(gap).unwrap();
        assert_eq!(game.status, GameStatus::Winner(Role::Trapper));
    }

    #[test]
    fn mouse_wins_on_border() {
        let mut game = GameState::new(&[]);
        game.mouse = Pos { row: 1, col: 5 };
        game.turn = Role::Mouse;

        game.move_mouse(Pos { row: 0, col: 5 }).unwrap();
        assert_eq!(game.status, GameStatus::Winner(Role::Mouse));
    }
}
*/