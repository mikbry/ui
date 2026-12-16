//! P2-P3, X1-X10, W1-W7, N0-N2 and I1-I2 for one paragraph.

use super::BidiClass::{self, *};
use super::{paired_bracket, MAX_BRACKET_STACK, MAX_DEPTH};

fn is_isolate_initiator(c: BidiClass) -> bool {
    matches!(c, LRI | RLI | FSI)
}

/// BD9: matching PDI for each isolate initiator, and the reverse map.
fn match_isolates(orig: &[BidiClass]) -> (Vec<Option<usize>>, Vec<Option<usize>>) {
    let mut pdi = vec![None; orig.len()];
    let mut init = vec![None; orig.len()];
    let mut stack = Vec::new();
    for (i, &c) in orig.iter().enumerate() {
        if is_isolate_initiator(c) {
            stack.push(i);
        } else if c == PDI {
            if let Some(o) = stack.pop() {
                pdi[o] = Some(i);
                init[i] = Some(o);
            }
        }
    }
    (pdi, init)
}

/// P2/P3 over `start..end`, skipping isolated content.
fn first_strong(
    orig: &[BidiClass],
    matching_pdi: &[Option<usize>],
    start: usize,
    end: usize,
) -> Option<u8> {
    let mut i = start;
    while i < end {
        match orig[i] {
            L => return Some(0),
            R | AL => return Some(1),
            LRI | RLI | FSI => i = matching_pdi[i]?,
            _ => {}
        }
        i += 1;
    }
    None
}

#[derive(Clone, Copy)]
struct Status {
    level: u8,
    ovr: Option<BidiClass>,
    isolate: bool,
}

fn next_level(level: u8, rtl: bool) -> u8 {
    // Computed in wider type; MAX_DEPTH + 2 still fits in u8.
    if rtl {
        (level + 1) | 1
    } else {
        (level + 2) & !1
    }
}

/// Returns `(paragraph level, per-character resolved levels)`. `orig` holds
/// the characters' original `Bidi_Class` values.
pub(super) fn resolve_paragraph(
    chars: &[char],
    orig: &[BidiClass],
    base: Option<u8>,
) -> (u8, Vec<u8>) {
    let n = chars.len();
    let (matching_pdi, matching_init) = match_isolates(orig);
    let para = base.unwrap_or_else(|| first_strong(orig, &matching_pdi, 0, n).unwrap_or(0));

    // X1-X8: explicit levels and directional overrides.
    let mut cls = orig.to_vec();
    let mut levels = vec![para; n];
    let mut stack = vec![Status {
        level: para,
        ovr: None,
        isolate: false,
    }];
    let (mut overflow_isolate, mut overflow_embedding, mut valid_isolate) =
        (0usize, 0usize, 0usize);
    for i in 0..n {
        let top = *stack.last().expect("stack never empties");
        match orig[i] {
            RLE | LRE | RLO | LRO => {
                levels[i] = top.level;
                let rtl = matches!(orig[i], RLE | RLO);
                let level = next_level(top.level, rtl);
                if level <= MAX_DEPTH && overflow_isolate == 0 && overflow_embedding == 0 {
                    let ovr = match orig[i] {
                        RLO => Some(R),
                        LRO => Some(L),
                        _ => None,
                    };
                    stack.push(Status {
                        level,
                        ovr,
                        isolate: false,
                    });
                } else if overflow_isolate == 0 {
                    overflow_embedding += 1;
                }
            }
            RLI | LRI | FSI => {
                levels[i] = top.level;
                if let Some(o) = top.ovr {
                    cls[i] = o;
                }
                let rtl = match orig[i] {
                    RLI => true,
                    LRI => false,
                    _ => {
                        let end = matching_pdi[i].unwrap_or(n);
                        first_strong(orig, &matching_pdi, i + 1, end) == Some(1)
                    }
                };
                let level = next_level(top.level, rtl);
                if level <= MAX_DEPTH && overflow_isolate == 0 && overflow_embedding == 0 {
                    valid_isolate += 1;
                    stack.push(Status {
                        level,
                        ovr: None,
                        isolate: true,
                    });
                } else {
                    overflow_isolate += 1;
                }
            }
            PDI => {
                if overflow_isolate > 0 {
                    overflow_isolate -= 1;
                } else if valid_isolate > 0 {
                    overflow_embedding = 0;
                    while !stack.last().expect("stack").isolate {
                        stack.pop();
                    }
                    stack.pop();
                    valid_isolate -= 1;
                }
                let top = *stack.last().expect("stack never empties");
                levels[i] = top.level;
                if let Some(o) = top.ovr {
                    cls[i] = o;
                }
            }
            PDF => {
                levels[i] = top.level;
                if overflow_isolate > 0 {
                } else if overflow_embedding > 0 {
                    overflow_embedding -= 1;
                } else if !top.isolate && stack.len() >= 2 {
                    stack.pop();
                }
            }
            B => levels[i] = para,
            BN => levels[i] = top.level,
            _ => {
                levels[i] = top.level;
                if let Some(o) = top.ovr {
                    cls[i] = o;
                }
            }
        }
    }

    // X9/X10: isolating run sequences over the characters that remain.
    let kept: Vec<usize> = (0..n).filter(|&i| !orig[i].removed_by_x9()).collect();
    let mut kept_pos = vec![usize::MAX; n];
    for (p, &i) in kept.iter().enumerate() {
        kept_pos[i] = p;
    }
    let mut runs: Vec<Vec<usize>> = Vec::new();
    let mut run_of = vec![usize::MAX; n];
    for &i in &kept {
        match runs.last_mut() {
            Some(run) if levels[*run.last().expect("nonempty")] == levels[i] => run.push(i),
            _ => runs.push(vec![i]),
        }
        run_of[i] = runs.len() - 1;
    }

    let mut out = vec![para; n];
    for first_run in 0..runs.len() {
        let head = runs[first_run][0];
        if orig[head] == PDI && matching_init[head].is_some() {
            continue;
        }
        let mut seq: Vec<usize> = Vec::new();
        let mut run = first_run;
        loop {
            seq.extend(&runs[run]);
            let last = *seq.last().expect("nonempty");
            match matching_pdi[last].filter(|_| is_isolate_initiator(orig[last])) {
                Some(p) => run = run_of[p],
                None => break,
            }
        }
        let level = levels[seq[0]];
        let before = kept_pos[seq[0]]
            .checked_sub(1)
            .map_or(para, |p| levels[kept[p]]);
        let last = *seq.last().expect("nonempty");
        let after = if is_isolate_initiator(orig[last]) {
            para
        } else {
            kept.get(kept_pos[last] + 1).map_or(para, |&i| levels[i])
        };
        let sos = if level.max(before) % 2 == 1 { R } else { L };
        let eos = if level.max(after) % 2 == 1 { R } else { L };
        let resolved = resolve_sequence(chars, orig, &cls, &seq, level, sos, eos);
        for (&i, lv) in seq.iter().zip(resolved) {
            out[i] = lv;
        }
    }

    // X9-removed characters take the previous character's level.
    let mut prev = para;
    for i in 0..n {
        if orig[i].removed_by_x9() {
            out[i] = prev;
        } else {
            prev = out[i];
        }
    }
    (para, out)
}

fn strong(c: BidiClass) -> Option<BidiClass> {
    match c {
        L => Some(L),
        R | EN | AN => Some(R),
        _ => None,
    }
}

fn resolve_sequence(
    chars: &[char],
    orig: &[BidiClass],
    cls: &[BidiClass],
    seq: &[usize],
    level: u8,
    sos: BidiClass,
    eos: BidiClass,
) -> Vec<u8> {
    let len = seq.len();
    let mut t: Vec<BidiClass> = seq.iter().map(|&i| cls[i]).collect();
    let o: Vec<BidiClass> = seq.iter().map(|&i| orig[i]).collect();

    // W1
    let mut prev = sos;
    for c in t.iter_mut() {
        if *c == NSM {
            *c = match prev {
                LRI | RLI | FSI | PDI => ON,
                p => p,
            };
        }
        prev = *c;
    }
    // W2, W3
    let mut last_strong = sos;
    for c in t.iter_mut() {
        match *c {
            L | R | AL => last_strong = *c,
            EN if last_strong == AL => *c = AN,
            _ => {}
        }
    }
    for c in t.iter_mut() {
        if *c == AL {
            *c = R;
        }
    }
    // W4
    for k in 1..len.saturating_sub(1) {
        match t[k] {
            ES if t[k - 1] == EN && t[k + 1] == EN => t[k] = EN,
            CS if t[k - 1] == t[k + 1] && matches!(t[k - 1], EN | AN) => t[k] = t[k - 1],
            _ => {}
        }
    }
    // W5
    let mut k = 0;
    while k < len {
        if t[k] == ET {
            let s = k;
            while k < len && t[k] == ET {
                k += 1;
            }
            if (s > 0 && t[s - 1] == EN) || (k < len && t[k] == EN) {
                t[s..k].fill(EN);
            }
        } else {
            k += 1;
        }
    }
    // W6
    for c in t.iter_mut() {
        if matches!(*c, ES | ET | CS) {
            *c = ON;
        }
    }
    // W7
    let mut ls = sos;
    for c in t.iter_mut() {
        match *c {
            L | R => ls = *c,
            EN if ls == L => *c = L,
            _ => {}
        }
    }

    let e = if level.is_multiple_of(2) { L } else { R };
    let opposite = if e == L { R } else { L };

    // N0: BD16 pair identification, then pair resolution in opener order.
    let mut stack: Vec<(char, usize)> = Vec::new();
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    for k in 0..len {
        if t[k] != ON {
            continue;
        }
        let Some((pair, open)) = paired_bracket(chars[seq[k]]) else {
            continue;
        };
        if open {
            if stack.len() == MAX_BRACKET_STACK {
                break;
            }
            stack.push((canonical_bracket(pair), k));
        } else {
            let close = canonical_bracket(chars[seq[k]]);
            if let Some(pos) = stack.iter().rposition(|&(c, _)| c == close) {
                pairs.push((stack[pos].1, k));
                stack.truncate(pos);
            }
        }
    }
    pairs.sort_unstable();
    for (open, close) in pairs {
        let (mut found_e, mut found_opposite) = (false, false);
        for &c in &t[open + 1..close] {
            match strong(c) {
                Some(s) if s == e => found_e = true,
                Some(_) => found_opposite = true,
                None => {}
            }
        }
        let new = if found_e {
            e
        } else if found_opposite {
            let context = t[..open]
                .iter()
                .rev()
                .find_map(|&c| strong(c))
                .unwrap_or(sos);
            if context == opposite {
                opposite
            } else {
                e
            }
        } else {
            continue;
        };
        for b in [open, close] {
            t[b] = new;
            let mut j = b + 1;
            while j < len && o[j] == NSM {
                t[j] = new;
                j += 1;
            }
        }
    }

    // N1, N2
    let neutral = |c: BidiClass| matches!(c, B | S | WS | ON | FSI | LRI | RLI | PDI);
    let dir = |c: BidiClass| if c == L { L } else { R };
    let mut k = 0;
    while k < len {
        if neutral(t[k]) {
            let s = k;
            while k < len && neutral(t[k]) {
                k += 1;
            }
            let before = if s == 0 { sos } else { dir(t[s - 1]) };
            let after = if k == len { eos } else { dir(t[k]) };
            t[s..k].fill(if before == after { before } else { e });
        } else {
            k += 1;
        }
    }

    // I1, I2
    t.iter()
        .map(|&c| {
            level
                + match (level.is_multiple_of(2), c) {
                    (true, R) => 1,
                    (true, AN | EN) => 2,
                    (false, L | EN | AN) => 1,
                    _ => 0,
                }
        })
        .collect()
}

/// Canonical equivalents among paired brackets (UAX #9 BD16).
fn canonical_bracket(c: char) -> char {
    match c {
        '\u{2329}' => '\u{3008}',
        '\u{232A}' => '\u{3009}',
        c => c,
    }
}
