//! Arabic joining actions (the cursive-joining state machine for dual-,
//! right- and non-joining letters; transparent marks do not move it).

use super::normalize::Join;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Action {
    Isol,
    Fina,
    Medi,
    Init,
    None,
}

/// (action for the previous letter, action for this one, next state).
const TABLE: [[(Action, Action, usize); 4]; 4] = {
    use Action::{Fina, Init, Isol, Medi, None as N};
    [
        // U, R, D, T-unused ordering below: indices are U=0, R=1, D=2.
        [(N, N, 0), (N, Isol, 1), (N, Isol, 2), (N, N, 0)],
        [(N, N, 0), (N, Isol, 1), (N, Isol, 2), (N, N, 0)],
        [(N, N, 0), (Init, Fina, 1), (Init, Fina, 3), (N, N, 0)],
        [(N, N, 0), (Medi, Fina, 1), (Medi, Fina, 3), (N, N, 0)],
    ]
};

/// One action per scalar. Marks are transparent and get `Action::None`.
pub(super) fn actions(types: &[Join]) -> Vec<Action> {
    let mut out = vec![Action::None; types.len()];
    let mut prev: Option<usize> = None;
    let mut state = 0usize;
    for (i, &t) in types.iter().enumerate() {
        let col = match t {
            Join::T => continue,
            Join::U => 0,
            Join::R => 1,
            Join::D => 2,
        };
        let (prev_action, this_action, next) = TABLE[state][col];
        if let (Some(p), true) = (prev, prev_action != Action::None) {
            out[p] = prev_action;
        }
        out[i] = this_action;
        prev = Some(i);
        state = next;
    }
    out
}
