use std::sync::RwLock;

#[derive(Debug, Clone)]
pub struct Navigation {
    stack: Vec<i64>,
}

impl Navigation {
    pub fn new(root_id: i64) -> Self {
        Self {
            stack: vec![root_id],
        }
    }

    pub fn current(&self) -> i64 {
        *self.stack.last().expect("navigation stack empty")
    }

    pub fn push(&mut self, page_id: i64) {
        self.stack.push(page_id);
    }

    pub fn pop(&mut self) {
        if self.stack.len() > 1 {
            self.stack.pop();
        }
    }

    pub fn home(&mut self, root_id: i64) {
        self.stack.clear();
        self.stack.push(root_id);
    }

    /// Garde les `len` premiers niveaux (au moins la racine).
    pub fn truncate(&mut self, len: usize) {
        self.stack.truncate(len.max(1));
    }

    pub fn is_at_root(&self) -> bool {
        self.stack.len() <= 1
    }

    pub fn depth(&self) -> usize {
        self.stack.len()
    }

    pub fn stack(&self) -> &[i64] {
        &self.stack
    }
}

/// Limites de taille de la grille (lisibilité des touches plus que performances).
pub const MIN_ROWS: i32 = 1;
pub const MAX_ROWS: i32 = 8;
pub const MIN_COLS: i32 = 1;
pub const MAX_COLS: i32 = 10;

/// Disposition de la grille, choisie dans Réglages → Grille.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridLayout {
    pub rows: i32,
    pub cols: i32,
    /// Touche Accueil au centre de la grille.
    pub show_home: bool,
    /// Touche Retour en bas à droite, dans les sous-dossiers.
    pub show_back: bool,
}

impl Default for GridLayout {
    fn default() -> Self {
        Self { rows: 3, cols: 5, show_home: true, show_back: true }
    }
}

impl GridLayout {
    pub fn new(rows: i32, cols: i32, show_home: bool, show_back: bool) -> Self {
        Self {
            rows: rows.clamp(MIN_ROWS, MAX_ROWS),
            cols: cols.clamp(MIN_COLS, MAX_COLS),
            show_home,
            show_back,
        }
    }

    pub fn cell_count(&self) -> usize {
        (self.rows * self.cols) as usize
    }

    /// Accueil : case centrale (en 3×5 : ligne 2, colonne 3, comme avant).
    pub fn home_cell(&self) -> Option<(i32, i32)> {
        self.show_home.then_some((self.rows / 2, self.cols / 2))
    }

    /// Retour : case en bas à droite, sauf si elle tombe sur l'Accueil (grille 1×1).
    pub fn back_cell(&self) -> Option<(i32, i32)> {
        let cell = (self.rows - 1, self.cols - 1);
        (self.show_back && Some(cell) != self.home_cell()).then_some(cell)
    }
}

static GRID: RwLock<GridLayout> = RwLock::new(GridLayout {
    rows: 3,
    cols: 5,
    show_home: true,
    show_back: true,
});

pub fn grid() -> GridLayout {
    *GRID.read().unwrap_or_else(|e| e.into_inner())
}

pub fn set_grid(layout: GridLayout) {
    if let Ok(mut g) = GRID.write() {
        *g = layout;
    }
}

pub fn is_home_slot(row: i32, col: i32) -> bool {
    grid().home_cell() == Some((row, col))
}

pub fn is_back_slot(row: i32, col: i32) -> bool {
    grid().back_cell() == Some((row, col))
}

pub fn is_reserved_slot(row: i32, col: i32, at_root: bool) -> bool {
    if is_home_slot(row, col) {
        return true;
    }
    if !at_root && is_back_slot(row, col) {
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navigation_stack() {
        let mut nav = Navigation::new(1);
        nav.push(2);
        assert_eq!(nav.current(), 2);
        nav.pop();
        assert_eq!(nav.current(), 1);
        nav.home(1);
        assert!(nav.is_at_root());
    }
}

#[cfg(test)]
mod grid_tests {
    use super::GridLayout;

    #[test]
    fn default_grid_keeps_historic_positions() {
        let g = GridLayout::default();
        assert_eq!(g.home_cell(), Some((1, 2)));
        assert_eq!(g.back_cell(), Some((2, 4)));
    }

    #[test]
    fn home_is_centred_and_back_bottom_right() {
        let g = GridLayout::new(4, 8, true, true);
        assert_eq!(g.home_cell(), Some((2, 4)));
        assert_eq!(g.back_cell(), Some((3, 7)));
        assert_eq!(g.cell_count(), 32);
    }

    #[test]
    fn keys_can_be_hidden() {
        let g = GridLayout::new(3, 5, false, false);
        assert_eq!(g.home_cell(), None);
        assert_eq!(g.back_cell(), None);
    }

    #[test]
    fn size_is_clamped_and_1x1_has_no_back_over_home() {
        let g = GridLayout::new(0, 99, true, true);
        assert_eq!((g.rows, g.cols), (1, 10));
        let one = GridLayout::new(1, 1, true, true);
        assert_eq!(one.home_cell(), Some((0, 0)));
        assert_eq!(one.back_cell(), None);
    }
}
