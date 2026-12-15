//! A Type 2 charstring interpreter for static CFF outlines.
//!
//! Supported: every path, hint, flex, subroutine and (deprecated) arithmetic
//! operator of Adobe Technical Note 5177, including `endchar` accented
//! characters. Hints are consumed only to find the hintmask length. Values are
//! `f64`, so fractional operands keep their full 16.16 precision.
//!
//! Evaluation is bounded: the operand stack, subroutine depth and total
//! operator count are all capped, and every read of the charstring is checked.
//! Operators the specification reserves clear the stack and are ignored.

use super::table::Index;

/// CFF 2 raises Type 2's 48-entry operand stack to 513. Accept the larger
/// limit so a font is never rejected for stack depth alone.
const MAX_STACK: usize = 513;
/// Type 2 Appendix B: maximum subroutine nesting.
const MAX_SUBR_DEPTH: u32 = 10;
/// Total operators and operands one glyph may execute.
const MAX_OPERATIONS: u32 = 1_000_000;
/// The largest operand or intermediate value accepted.
const MAX_MAGNITUDE: f64 = 1.0e9;
/// Size of the `put`/`get` transient array.
const STORAGE_SIZE: usize = 32;

/// The charstring was malformed, or exceeded one of the evaluation limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Invalid;

type Result<T> = std::result::Result<T, Invalid>;

/// Receives path commands in charstring units, before the font matrix.
pub(super) trait Sink {
    fn move_to(&mut self, x: f64, y: f64);
    fn line_to(&mut self, x: f64, y: f64);
    fn curve_to(&mut self, c1: [f64; 2], c2: [f64; 2], end: [f64; 2]);
    fn close(&mut self);
}

/// Drops the degenerate elements FreeType does not emit: zero-length lines,
/// empty contours, and a final line that returns to the contour's start (the
/// close covers it). Keeping one element pending is what lets it see the last
/// line before a close.
struct DegenerateFilter<'a> {
    inner: &'a mut dyn Sink,
    open: bool,
    start: Option<[f64; 2]>,
    pending: Option<Pending>,
}

#[derive(Clone, Copy)]
enum Pending {
    Move([f64; 2]),
    Line([f64; 2]),
    Curve([[f64; 2]; 3]),
}

impl Pending {
    fn target(self) -> [f64; 2] {
        match self {
            Self::Move(point) | Self::Line(point) => point,
            Self::Curve([.., end]) => end,
        }
    }
}

impl<'a> DegenerateFilter<'a> {
    fn new(inner: &'a mut dyn Sink) -> Self {
        Self {
            inner,
            open: false,
            start: None,
            pending: None,
        }
    }

    fn flush(&mut self, closing: bool) {
        match self.pending.take() {
            Some(Pending::Move([x, y])) if !closing => {
                self.open = true;
                self.inner.move_to(x, y);
                self.start = Some([x, y]);
            }
            Some(Pending::Line([x, y])) if !closing || self.start != Some([x, y]) => {
                self.inner.line_to(x, y);
            }
            Some(Pending::Curve([c1, c2, end])) => self.inner.curve_to(c1, c2, end),
            _ => {}
        }
    }
}

impl Sink for DegenerateFilter<'_> {
    fn move_to(&mut self, x: f64, y: f64) {
        self.pending = Some(Pending::Move([x, y]));
    }

    fn line_to(&mut self, x: f64, y: f64) {
        if self
            .pending
            .is_some_and(|pending| pending.target() == [x, y])
        {
            return;
        }
        self.flush(false);
        self.pending = Some(Pending::Line([x, y]));
    }

    fn curve_to(&mut self, c1: [f64; 2], c2: [f64; 2], end: [f64; 2]) {
        self.flush(false);
        self.pending = Some(Pending::Curve([c1, c2, end]));
    }

    fn close(&mut self) {
        self.flush(true);
        if self.open {
            self.inner.close();
            self.open = false;
        }
    }
}

/// What a charstring may call or refer to.
pub(super) struct Context<'a> {
    pub global_subrs: Index<'a>,
    pub local_subrs: Option<Index<'a>>,
    /// The charstring of the glyph named by a Standard Encoding code, for
    /// `endchar` accented characters.
    pub seac_component: &'a dyn Fn(u8) -> Option<&'a [u8]>,
}

/// Run `charstring`, sending its outline to `sink`.
pub(super) fn evaluate(
    context: &Context<'_>,
    charstring: &[u8],
    sink: &mut dyn Sink,
) -> Result<()> {
    let mut sink = DegenerateFilter::new(sink);
    let mut state = State {
        context,
        sink: &mut sink,
        stack: [0.0; MAX_STACK],
        len: 0,
        x: 0.0,
        y: 0.0,
        open: false,
        seen_width: false,
        stems: 0,
        operations: 0,
        storage: [0.0; STORAGE_SIZE],
        in_seac: false,
    };
    state.run(charstring, 0)?;
    state.finish_path();
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Flow {
    /// The charstring or subroutine ran to its end or a `return`.
    Continue,
    /// `endchar` ran: stop every enclosing subroutine too.
    End,
}

struct State<'a, 'b> {
    context: &'b Context<'a>,
    sink: &'b mut dyn Sink,
    stack: [f64; MAX_STACK],
    len: usize,
    x: f64,
    y: f64,
    open: bool,
    /// The first stack-clearing operator may carry the advance width.
    seen_width: bool,
    stems: usize,
    operations: u32,
    storage: [f64; STORAGE_SIZE],
    in_seac: bool,
}

impl State<'_, '_> {
    fn push(&mut self, value: f64) -> Result<()> {
        // Reject overflow here. 16.16 values never exceed 2^15, so anything
        // beyond this bound came from arithmetic that a font cannot mean.
        if value.is_nan() || value.abs() > MAX_MAGNITUDE || self.len == MAX_STACK {
            return Err(Invalid);
        }
        self.stack[self.len] = value;
        self.len += 1;
        Ok(())
    }

    fn pop(&mut self) -> Result<f64> {
        self.len = self.len.checked_sub(1).ok_or(Invalid)?;
        Ok(self.stack[self.len])
    }

    fn pop_int(&mut self) -> Result<i32> {
        Ok(self.pop()? as i32)
    }

    fn clear(&mut self) {
        self.len = 0;
    }

    /// Drop the leading advance width if this is the first stack-clearing
    /// operator and it carries one more operand than its signature needs.
    fn take_width(&mut self, has_width: bool) {
        if has_width && !self.seen_width {
            self.stack.copy_within(1..self.len, 0);
            self.len -= 1;
        }
        self.seen_width = true;
    }

    fn ensure_open(&mut self) {
        if !self.open {
            self.open = true;
            self.sink.move_to(self.x, self.y);
        }
    }

    fn finish_path(&mut self) {
        if self.open {
            self.open = false;
            self.sink.close();
        }
    }

    fn move_by(&mut self, dx: f64, dy: f64) {
        self.finish_path();
        self.x += dx;
        self.y += dy;
        self.open = true;
        self.sink.move_to(self.x, self.y);
    }

    fn line_by(&mut self, dx: f64, dy: f64) {
        self.ensure_open();
        self.x += dx;
        self.y += dy;
        self.sink.line_to(self.x, self.y);
    }

    fn curve_by(&mut self, [dx1, dy1, dx2, dy2, dx3, dy3]: [f64; 6]) {
        self.ensure_open();
        let c1 = [self.x + dx1, self.y + dy1];
        let c2 = [c1[0] + dx2, c1[1] + dy2];
        let end = [c2[0] + dx3, c2[1] + dy3];
        self.sink.curve_to(c1, c2, end);
        [self.x, self.y] = end;
    }

    fn run(&mut self, data: &[u8], depth: u32) -> Result<Flow> {
        if depth > MAX_SUBR_DEPTH {
            return Err(Invalid);
        }
        let mut pos = 0;
        while pos < data.len() {
            self.operations += 1;
            if self.operations > MAX_OPERATIONS {
                return Err(Invalid);
            }
            let b0 = data[pos];
            pos += 1;
            let value = match b0 {
                28 => {
                    let bytes = data.get(pos..pos + 2).ok_or(Invalid)?;
                    pos += 2;
                    f64::from(i16::from_be_bytes([bytes[0], bytes[1]]))
                }
                32..=246 => f64::from(b0) - 139.0,
                247..=250 => {
                    let b1 = *data.get(pos).ok_or(Invalid)?;
                    pos += 1;
                    f64::from((u16::from(b0) - 247) * 256 + u16::from(b1) + 108)
                }
                251..=254 => {
                    let b1 = *data.get(pos).ok_or(Invalid)?;
                    pos += 1;
                    -f64::from((u16::from(b0) - 251) * 256 + u16::from(b1) + 108)
                }
                255 => {
                    let bytes = data.get(pos..pos + 4).ok_or(Invalid)?;
                    pos += 4;
                    // 16.16 fixed point.
                    f64::from(i32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
                        / 65536.0
                }
                _ => {
                    let operator = if b0 == 12 {
                        let b1 = *data.get(pos).ok_or(Invalid)?;
                        pos += 1;
                        0x0c00 | u16::from(b1)
                    } else {
                        u16::from(b0)
                    };
                    match self.operator(operator, data, &mut pos, depth)? {
                        Op::Next => continue,
                        Op::Return => return Ok(Flow::Continue),
                        Op::End => return Ok(Flow::End),
                    }
                }
            };
            self.push(value)?;
        }
        Ok(Flow::Continue)
    }

    fn operator(&mut self, operator: u16, data: &[u8], pos: &mut usize, depth: u32) -> Result<Op> {
        match operator {
            // hstem, vstem, hstemhm, vstemhm
            1 | 3 | 18 | 23 => {
                self.take_width(self.len % 2 == 1);
                self.stems += self.len / 2;
                self.clear();
            }
            // hintmask, cntrmask: leading operands are implied vstemhm stems.
            19 | 20 => {
                self.take_width(self.len % 2 == 1);
                self.stems += self.len / 2;
                self.clear();
                let count = self.stems.div_ceil(8);
                let end = pos.checked_add(count).ok_or(Invalid)?;
                data.get(*pos..end).ok_or(Invalid)?;
                *pos = end;
            }
            // rmoveto
            21 => {
                self.take_width(self.len > 2);
                let [dx, dy] = self.last::<2>()?;
                self.move_by(dx, dy);
                self.clear();
            }
            // hmoveto, vmoveto
            22 | 4 => {
                self.take_width(self.len > 1);
                let [delta] = self.last::<1>()?;
                if operator == 22 {
                    self.move_by(delta, 0.0);
                } else {
                    self.move_by(0.0, delta);
                }
                self.clear();
            }
            // rlineto
            5 => {
                for i in (0..self.len - self.len % 2).step_by(2) {
                    self.line_by(self.stack[i], self.stack[i + 1]);
                }
                self.clear();
            }
            // hlineto, vlineto: alternate axes, starting horizontally or not.
            6 | 7 => {
                let mut horizontal = operator == 6;
                for i in 0..self.len {
                    let delta = self.stack[i];
                    if horizontal {
                        self.line_by(delta, 0.0);
                    } else {
                        self.line_by(0.0, delta);
                    }
                    horizontal = !horizontal;
                }
                self.clear();
            }
            // rrcurveto
            8 => {
                let mut i = 0;
                while self.len - i >= 6 {
                    self.curve_by(self.six(i));
                    i += 6;
                }
                self.clear();
            }
            // rcurveline: curves, then one closing line.
            24 => {
                let mut i = 0;
                while self.len - i >= 6 {
                    self.curve_by(self.six(i));
                    i += 6;
                }
                let [dx, dy] = self.pair(i)?;
                self.line_by(dx, dy);
                self.clear();
            }
            // rlinecurve: lines, then one closing curve.
            25 => {
                let mut i = 0;
                while self.len - i > 6 {
                    let [dx, dy] = self.pair(i)?;
                    self.line_by(dx, dy);
                    i += 2;
                }
                while self.len - i >= 6 {
                    self.curve_by(self.six(i));
                    i += 6;
                }
                self.clear();
            }
            // vvcurveto: an optional leading dx, then curves ending vertical.
            // hhcurveto: an optional leading dy, then curves ending horizontal.
            26 | 27 => {
                // Like FreeType, clear the second bit of a malformed count and
                // skip the operands it cuts off.
                let count = self.len & !2;
                let mut i = self.len - count;
                while i < count {
                    let lead = if (count - i) % 2 == 1 {
                        i += 1;
                        self.stack[i - 1]
                    } else {
                        0.0
                    };
                    let [a, b, c, d] = self.quad(i)?;
                    if operator == 26 {
                        self.curve_by([lead, a, b, c, 0.0, d]);
                    } else {
                        self.curve_by([a, lead, b, c, d, 0.0]);
                    }
                    i += 4;
                }
                self.clear();
            }
            // hvcurveto, vhcurveto: curves alternating start tangent.
            31 | 30 => {
                let count = self.len & !2;
                let mut i = self.len - count;
                let mut horizontal = operator == 31;
                while i < count {
                    // Only the final curve may carry a fifth, free operand.
                    let has_last = count - i == 5;
                    let last = if has_last { self.stack[i + 4] } else { 0.0 };
                    let [a, b, c, d] = self.quad(i)?;
                    if horizontal {
                        self.curve_by([a, 0.0, b, c, last, d]);
                    } else {
                        self.curve_by([0.0, a, b, c, d, last]);
                    }
                    horizontal = !horizontal;
                    i += 4 + usize::from(has_last);
                }
                self.clear();
            }
            // callsubr, callgsubr
            10 | 29 => {
                let index = self.pop_int()?;
                let subrs = if operator == 10 {
                    self.context.local_subrs.ok_or(Invalid)?
                } else {
                    self.context.global_subrs
                };
                let subr = subrs
                    .get(subr_slot(subrs.count(), index).ok_or(Invalid)?)
                    .ok_or(Invalid)?;
                if self.run(subr, depth + 1)? == Flow::End {
                    return Ok(Op::End);
                }
            }
            // return
            11 => return Ok(Op::Return),
            // endchar
            14 => {
                self.take_width(self.len == 1 || self.len == 5);
                if self.len > 1 {
                    self.seac()?;
                }
                self.finish_path();
                return Ok(Op::End);
            }
            // dotsection (deprecated): no effect on the outline.
            0x0c00 => {}
            // flex, hflex, hflex1, flex1
            0x0c23 => {
                let c = self.first::<12>()?;
                self.curve_by([c[0], c[1], c[2], c[3], c[4], c[5]]);
                self.curve_by([c[6], c[7], c[8], c[9], c[10], c[11]]);
                self.clear();
            }
            0x0c22 => {
                let [dx1, dx2, dy2, dx3, dx4, dx5, dx6] = self.first::<7>()?;
                self.curve_by([dx1, 0.0, dx2, dy2, dx3, 0.0]);
                self.curve_by([dx4, 0.0, dx5, -dy2, dx6, 0.0]);
                self.clear();
            }
            0x0c24 => {
                let [dx1, dy1, dx2, dy2, dx3, dx4, dx5, dy5, dx6] = self.first::<9>()?;
                self.curve_by([dx1, dy1, dx2, dy2, dx3, 0.0]);
                self.curve_by([dx4, 0.0, dx5, dy5, dx6, -(dy1 + dy2 + dy5)]);
                self.clear();
            }
            0x0c25 => {
                let [dx1, dy1, dx2, dy2, dx3, dy3, dx4, dy4, dx5, dy5, d6] = self.first::<11>()?;
                let dx = dx1 + dx2 + dx3 + dx4 + dx5;
                let dy = dy1 + dy2 + dy3 + dy4 + dy5;
                // The final point returns to the start on the minor axis.
                let [dx6, dy6] = if dx.abs() > dy.abs() {
                    [d6, -dy]
                } else {
                    [-dx, d6]
                };
                self.curve_by([dx1, dy1, dx2, dy2, dx3, dy3]);
                self.curve_by([dx4, dy4, dx5, dy5, dx6, dy6]);
                self.clear();
            }
            // Arithmetic, storage and logic operators (deprecated). None of
            // these clear the stack.
            0x0c03 | 0x0c04 | 0x0c0f => {
                let b = self.pop()?;
                let a = self.pop()?;
                let answer = match operator {
                    0x0c03 => a != 0.0 && b != 0.0,
                    0x0c04 => a != 0.0 || b != 0.0,
                    _ => a == b,
                };
                self.push(f64::from(u8::from(answer)))?;
            }
            0x0c05 => {
                let a = self.pop()?;
                self.push(f64::from(u8::from(a == 0.0)))?;
            }
            0x0c09 => {
                let a = self.pop()?;
                self.push(a.abs())?;
            }
            0x0c0e => {
                let a = self.pop()?;
                self.push(-a)?;
            }
            0x0c0a | 0x0c0b | 0x0c0c | 0x0c18 => {
                let b = self.pop()?;
                let a = self.pop()?;
                self.push(match operator {
                    0x0c0a => a + b,
                    0x0c0b => a - b,
                    0x0c0c => a / b, // A zero divisor is non-finite, so rejected.
                    _ => a * b,
                })?;
            }
            0x0c1a => {
                let a = self.pop()?;
                self.push(a.max(0.0).sqrt())?;
            }
            // random: a fixed value keeps outlines deterministic.
            0x0c17 => self.push(0.5)?,
            0x0c12 => {
                self.pop()?;
            }
            0x0c1b => {
                let a = self.pop()?;
                self.push(a)?;
                self.push(a)?;
            }
            0x0c1c => {
                let b = self.pop()?;
                let a = self.pop()?;
                self.push(b)?;
                self.push(a)?;
            }
            0x0c1d => {
                let index = self.pop_int()?;
                if self.len > 0 {
                    // A negative index names the top; one past the end, the
                    // bottom.
                    let from_top = usize::try_from(index).unwrap_or(0).min(self.len - 1);
                    self.push(self.stack[self.len - 1 - from_top])?;
                }
            }
            0x0c1e => {
                let shift = self.pop_int()?;
                let count = usize::try_from(self.pop_int()?).map_err(|_| Invalid)?;
                if count > self.len {
                    return Err(Invalid);
                }
                if count > 0 {
                    let shift = shift.rem_euclid(count as i32) as usize;
                    self.stack[self.len - count..self.len].rotate_right(shift);
                }
            }
            0x0c14 => {
                let index = self.pop_int()?;
                let value = self.pop()?;
                if let Some(slot) = usize::try_from(index)
                    .ok()
                    .and_then(|i| self.storage.get_mut(i))
                {
                    *slot = value;
                }
            }
            0x0c15 => {
                let index = self.pop_int()?;
                if let Some(&value) = usize::try_from(index)
                    .ok()
                    .and_then(|i| self.storage.get(i))
                {
                    self.push(value)?;
                }
            }
            0x0c16 => {
                let v2 = self.pop()?;
                let v1 = self.pop()?;
                let s2 = self.pop()?;
                let s1 = self.pop()?;
                self.push(if v1 <= v2 { s1 } else { s2 })?;
            }
            // Reserved operators clear the stack and are otherwise ignored.
            _ => self.clear(),
        }
        Ok(Op::Next)
    }

    /// Six operands from `start`. Callers check that they exist.
    fn six(&self, start: usize) -> [f64; 6] {
        std::array::from_fn(|k| self.stack[start + k])
    }

    fn quad(&self, start: usize) -> Result<[f64; 4]> {
        if start + 4 > self.len {
            return Err(Invalid);
        }
        Ok(std::array::from_fn(|k| self.stack[start + k]))
    }

    fn pair(&self, start: usize) -> Result<[f64; 2]> {
        if start + 2 > self.len {
            return Err(Invalid);
        }
        Ok([self.stack[start], self.stack[start + 1]])
    }

    /// The last `N` operands. Extra leading operands are ignored.
    fn last<const N: usize>(&self) -> Result<[f64; N]> {
        let start = self.len.checked_sub(N).ok_or(Invalid)?;
        Ok(std::array::from_fn(|i| self.stack[start + i]))
    }

    /// The first `N` operands. Extra trailing operands (flex depth) are
    /// ignored.
    fn first<const N: usize>(&self) -> Result<[f64; N]> {
        if self.len < N {
            return Err(Invalid);
        }
        Ok(std::array::from_fn(|i| self.stack[i]))
    }

    /// `endchar` with four operands: `adx ady bchar achar`, an accented
    /// character built from two Standard Encoding glyphs.
    fn seac(&mut self) -> Result<()> {
        if self.in_seac {
            return Err(Invalid);
        }
        let [adx, ady, base, accent] = self.last::<4>()?;
        let component = |code: f64| {
            let code = u8::try_from(code as i32).map_err(|_| Invalid)?;
            (self.context.seac_component)(code).ok_or(Invalid)
        };
        let (base, accent) = (component(base)?, component(accent)?);
        self.in_seac = true;
        // The accent is drawn first, offset from the origin, then the base.
        for (charstring, [x, y]) in [(accent, [adx, ady]), (base, [0.0, 0.0])] {
            self.clear();
            self.finish_path();
            (self.x, self.y) = (x, y);
            self.seen_width = false;
            self.stems = 0;
            self.run(charstring, 0)?;
            self.finish_path();
        }
        self.clear();
        Ok(())
    }
}

enum Op {
    Next,
    Return,
    End,
}

/// The subroutine slot a `callsubr` operand names: the operand plus the bias
/// that lets a one- or two-byte operand reach every subroutine.
fn subr_slot(count: u32, operand: i32) -> Option<usize> {
    let bias = match count {
        0..=1239 => 107,
        1240..=33899 => 1131,
        _ => 32768,
    };
    usize::try_from(i64::from(operand) + bias).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Cmd {
        Move([f64; 2]),
        Line([f64; 2]),
        Curve([f64; 2], [f64; 2], [f64; 2]),
        Close,
    }
    use Cmd::*;

    #[derive(Default)]
    struct Recorder(Vec<Cmd>);

    impl Sink for Recorder {
        fn move_to(&mut self, x: f64, y: f64) {
            self.0.push(Move([x, y]));
        }
        fn line_to(&mut self, x: f64, y: f64) {
            self.0.push(Line([x, y]));
        }
        fn curve_to(&mut self, c1: [f64; 2], c2: [f64; 2], end: [f64; 2]) {
            self.0.push(Curve(c1, c2, end));
        }
        fn close(&mut self) {
            self.0.push(Close);
        }
    }

    /// An operand: a 3-byte integer.
    fn n(value: i32) -> Vec<u8> {
        let [high, low] = (value as i16).to_be_bytes();
        vec![28, high, low]
    }

    /// A 16.16 fixed-point operand.
    fn fixed(value: f64) -> Vec<u8> {
        let mut bytes = vec![255];
        bytes.extend(((value * 65536.0) as i32).to_be_bytes());
        bytes
    }

    fn program(parts: &[&[u8]]) -> Vec<u8> {
        parts.concat()
    }

    /// Operands then one operator.
    fn op(args: &[i32], operator: &[u8]) -> Vec<u8> {
        args.iter()
            .flat_map(|&a| n(a))
            .chain(operator.iter().copied())
            .collect()
    }

    const ENDCHAR: u8 = 14;

    fn run_with_line(mut charstring: Vec<u8>) -> Vec<Cmd> {
        charstring.extend(op(&[1], &[6, ENDCHAR]));
        run(&charstring).unwrap()
    }

    fn empty_index() -> Index<'static> {
        Index::parse(&[0, 0]).unwrap()
    }

    fn index_bytes(objects: &[Vec<u8>]) -> Vec<u8> {
        if objects.is_empty() {
            return vec![0, 0];
        }
        let mut bytes = (objects.len() as u16).to_be_bytes().to_vec();
        bytes.push(2);
        let mut offset = 1u16;
        bytes.extend(offset.to_be_bytes());
        for object in objects {
            offset += object.len() as u16;
            bytes.extend(offset.to_be_bytes());
        }
        bytes.extend(objects.concat());
        bytes
    }

    fn run_with(
        context: &Context<'_>,
        charstring: &[u8],
    ) -> std::result::Result<Vec<Cmd>, Invalid> {
        let mut recorder = Recorder::default();
        evaluate(context, charstring, &mut recorder)?;
        Ok(recorder.0)
    }

    fn run(charstring: &[u8]) -> std::result::Result<Vec<Cmd>, Invalid> {
        let no_components = |_: u8| None;
        run_with(
            &Context {
                global_subrs: empty_index(),
                local_subrs: None,
                seac_component: &no_components,
            },
            charstring,
        )
    }

    /// Where a program's moveto goes. A contour needs a line to survive.
    fn first_move(mut charstring: Vec<u8>) -> [f64; 2] {
        charstring.extend(op(&[1], &[6, ENDCHAR]));
        match run(&charstring).unwrap()[0] {
            Move(point) => point,
            other => panic!("{other:?}"),
        }
    }

    /// Run `program`, which leaves its answer under a `0 rmoveto`, and return
    /// the x it moved to.
    fn answer(parts: &[&[u8]]) -> f64 {
        let mut charstring = program(parts);
        charstring.extend(op(&[0], &[21]));
        match run_with_line(charstring)[0] {
            Move([x, _]) => x,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn moves_and_lines() {
        let charstring = program(&[
            &op(&[100, 50], &[21]), // rmoveto
            &op(&[10, 20], &[5]),   // rlineto
            &op(&[5, -5], &[6]),    // hlineto: x then y
            &op(&[3], &[7]),        // vlineto
            &[ENDCHAR],
        ]);
        assert_eq!(
            run(&charstring).unwrap(),
            [
                Move([100.0, 50.0]),
                Line([110.0, 70.0]),
                Line([115.0, 70.0]),
                Line([115.0, 65.0]),
                Line([115.0, 68.0]),
                Close
            ]
        );
        // An advance width may precede the first moveto's operands.
        for (charstring, expected) in [
            (op(&[700, 100, 50], &[21]), [100.0, 50.0]),
            (op(&[700, 20], &[22]), [20.0, 0.0]),
            (op(&[700, 30], &[4]), [0.0, 30.0]),
            (op(&[20], &[22]), [20.0, 0.0]),
        ] {
            assert_eq!(first_move(charstring), expected);
        }
        // A line before any moveto starts at the origin.
        assert_eq!(
            run(&op(&[10, 10], &[5])).unwrap(),
            [Move([0.0, 0.0]), Line([10.0, 10.0]), Close]
        );
        // vlineto/hlineto alternate from their own axis.
        let charstring = program(&[&op(&[0, 0], &[21]), &op(&[1, 2, 3], &[7])]);
        assert_eq!(
            &run(&charstring).unwrap()[1..4],
            [Line([0.0, 1.0]), Line([2.0, 1.0]), Line([2.0, 4.0])]
        );
    }

    #[test]
    fn degenerate_elements_are_dropped() {
        // The line that returns to the start is the close.
        let square = program(&[&op(&[0, 0], &[21]), &op(&[10, 0, 0, 10, -10, -10], &[5])]);
        assert_eq!(
            run(&square).unwrap(),
            [
                Move([0.0, 0.0]),
                Line([10.0, 0.0]),
                Line([10.0, 10.0]),
                Close
            ]
        );
        // Zero-length lines and empty contours disappear.
        let charstring = program(&[
            &op(&[10, 10], &[21]),
            &op(&[20, 20], &[21]),
            &op(&[0, 0, 5, 0], &[5]),
        ]);
        assert_eq!(
            run(&charstring).unwrap(),
            [Move([30.0, 30.0]), Line([35.0, 30.0]), Close]
        );
        assert_eq!(run(&op(&[10, 10], &[21])).unwrap(), []);
        assert_eq!(run(&[ENDCHAR]).unwrap(), []);
    }

    #[test]
    fn curve_operators() {
        let from_origin = |args: &[i32], operator: u8| {
            let mut charstring = op(&[0, 0], &[21]);
            charstring.extend(op(args, &[operator]));
            let commands = run(&charstring).unwrap();
            // Drop the moveto and the trailing close.
            commands[1..commands.len() - 1].to_vec()
        };
        let c = |a: [f64; 2], b: [f64; 2], e: [f64; 2]| Curve(a, b, e);
        // rrcurveto
        assert_eq!(
            from_origin(&[10, 0, 20, 10, 0, 30], 8),
            [c([10.0, 0.0], [30.0, 10.0], [30.0, 40.0])]
        );
        // hhcurveto, without and with the leading dy
        assert_eq!(
            from_origin(&[2, 3, 4, 5], 27),
            [c([2.0, 0.0], [5.0, 4.0], [10.0, 4.0])]
        );
        assert_eq!(
            from_origin(&[1, 2, 3, 4, 5], 27),
            [c([2.0, 1.0], [5.0, 5.0], [10.0, 5.0])]
        );
        // vvcurveto with the leading dx
        assert_eq!(
            from_origin(&[1, 2, 3, 4, 5], 26),
            [c([1.0, 2.0], [4.0, 6.0], [4.0, 11.0])]
        );
        // hvcurveto: four operands, five (free final delta), and two curves
        assert_eq!(
            from_origin(&[10, 20, 30, 40], 31),
            [c([10.0, 0.0], [30.0, 30.0], [30.0, 70.0])]
        );
        assert_eq!(
            from_origin(&[10, 20, 30, 40, 5], 31),
            [c([10.0, 0.0], [30.0, 30.0], [35.0, 70.0])]
        );
        assert_eq!(
            from_origin(&[10, 20, 30, 40, 5, 6, 7, 8], 31),
            [
                c([10.0, 0.0], [30.0, 30.0], [30.0, 70.0]),
                c([30.0, 75.0], [36.0, 82.0], [44.0, 82.0])
            ]
        );
        // vhcurveto starts vertical
        assert_eq!(
            from_origin(&[10, 20, 30, 40], 30),
            [c([0.0, 10.0], [20.0, 40.0], [60.0, 40.0])]
        );
        // rcurveline and rlinecurve
        assert_eq!(
            from_origin(&[10, 0, 10, 10, 0, 10, 5, 5], 24),
            [
                c([10.0, 0.0], [20.0, 10.0], [20.0, 20.0]),
                Line([25.0, 25.0])
            ]
        );
        assert_eq!(
            from_origin(&[5, 5, 10, 0, 10, 10, 0, 10], 25),
            [Line([5.0, 5.0]), c([15.0, 5.0], [25.0, 15.0], [25.0, 25.0])]
        );
    }

    #[test]
    fn flex_operators_emit_two_curves() {
        let flex = |args: &[i32], escape: u8| {
            let mut charstring = op(&[0, 0], &[21]);
            charstring.extend(op(args, &[12, escape]));
            let commands = run(&charstring).unwrap();
            commands[1..commands.len() - 1].to_vec()
        };
        let c = |a: [f64; 2], b: [f64; 2], e: [f64; 2]| Curve(a, b, e);
        // flex ignores its trailing flex depth.
        assert_eq!(
            flex(&[10, 0, 10, 5, 10, 0, 10, 0, 10, -5, 10, 0, 50], 35),
            [
                c([10.0, 0.0], [20.0, 5.0], [30.0, 5.0]),
                c([40.0, 5.0], [50.0, 0.0], [60.0, 0.0])
            ]
        );
        assert_eq!(
            flex(&[10, 10, 5, 10, 10, 10, 10], 34), // hflex
            [
                c([10.0, 0.0], [20.0, 5.0], [30.0, 5.0]),
                c([40.0, 5.0], [50.0, 0.0], [60.0, 0.0])
            ]
        );
        assert_eq!(
            flex(&[10, 2, 10, 3, 10, 10, 10, -1, 10], 36), // hflex1
            [
                c([10.0, 2.0], [20.0, 5.0], [30.0, 5.0]),
                c([40.0, 5.0], [50.0, 4.0], [60.0, 0.0])
            ]
        );
        // flex1 closes on the axis with the larger total movement.
        assert_eq!(
            flex(&[10, 1, 10, 1, 10, 1, 10, 1, 10, 1, 10], 37),
            [
                c([10.0, 1.0], [20.0, 2.0], [30.0, 3.0]),
                c([40.0, 4.0], [50.0, 5.0], [60.0, 0.0])
            ]
        );
        assert_eq!(
            flex(&[1, 10, 1, 10, 1, 10, 1, 10, 1, 10, 10], 37),
            [
                c([1.0, 10.0], [2.0, 20.0], [3.0, 30.0]),
                c([4.0, 40.0], [5.0, 50.0], [0.0, 60.0])
            ]
        );
    }

    #[test]
    fn number_encodings() {
        let moved = |operand: &[u8]| first_move(program(&[operand, &n(0), &[21]]))[0];
        assert_eq!(moved(&[139]), 0.0);
        assert_eq!(moved(&[32]), -107.0);
        assert_eq!(moved(&[246]), 107.0);
        assert_eq!(moved(&[247, 0]), 108.0);
        assert_eq!(moved(&[250, 255]), 1131.0);
        assert_eq!(moved(&[251, 0]), -108.0);
        assert_eq!(moved(&[254, 255]), -1131.0);
        assert_eq!(moved(&n(-300)), -300.0);
        assert_eq!(moved(&fixed(0.75)), 0.75);
        assert_eq!(moved(&fixed(-12.125)), -12.125);
        // The smallest 16.16 step survives.
        assert_eq!(moved(&[255, 0, 0, 0, 1]), 1.0 / 65536.0);
    }

    #[test]
    fn arithmetic_storage_and_logic_operators() {
        let esc = |code: u8| vec![12, code];
        assert_eq!(answer(&[&n(6), &n(7), &esc(24)]), 42.0); // mul
        assert_eq!(answer(&[&n(10), &n(4), &esc(11)]), 6.0); // sub
        assert_eq!(answer(&[&n(10), &n(4), &esc(10)]), 14.0); // add
        assert_eq!(answer(&[&n(7), &n(2), &esc(12)]), 3.5); // div
        assert_eq!(answer(&[&n(5), &esc(14)]), -5.0); // neg
        assert_eq!(answer(&[&n(-5), &esc(9)]), 5.0); // abs
        assert_eq!(answer(&[&n(16), &esc(26)]), 4.0); // sqrt
        assert_eq!(answer(&[&n(5), &esc(27), &esc(10)]), 10.0); // dup add
        assert_eq!(answer(&[&n(1), &n(2), &esc(28), &esc(11)]), 1.0); // exch sub
        assert_eq!(answer(&[&n(9), &n(7), &esc(18)]), 9.0); // drop
        assert_eq!(answer(&[&n(10), &n(20), &n(30), &n(1), &esc(29)]), 20.0); // index
        assert_eq!(answer(&[&n(10), &n(20), &n(30), &n(-1), &esc(29)]), 30.0);
        assert_eq!(answer(&[&n(10), &n(20), &n(30), &n(99), &esc(29)]), 10.0);
        assert_eq!(answer(&[&n(1), &n(2), &n(3), &n(3), &n(1), &esc(30)]), 2.0); // roll
        assert_eq!(answer(&[&n(1), &n(2), &n(3), &n(3), &n(-1), &esc(30)]), 1.0);
        assert_eq!(answer(&[&n(42), &n(5), &esc(20), &n(5), &esc(21)]), 42.0); // put get
        assert_eq!(answer(&[&n(1), &n(2), &n(3), &n(4), &esc(22)]), 1.0); // ifelse
        assert_eq!(answer(&[&n(1), &n(2), &n(4), &n(3), &esc(22)]), 2.0);
        assert_eq!(answer(&[&n(1), &n(0), &esc(4)]), 1.0); // or
        assert_eq!(answer(&[&n(1), &n(0), &esc(3)]), 0.0); // and
        assert_eq!(answer(&[&n(0), &esc(5)]), 1.0); // not
        assert_eq!(answer(&[&n(3), &n(3), &esc(15)]), 1.0); // eq
        assert_eq!(answer(&[&esc(23)]), 0.5); // random is deterministic
                                              // A get outside the array pushes nothing; the stack stays short.
        assert_eq!(answer(&[&n(7), &n(40), &esc(21)]), 7.0);
        // Fractional operands survive arithmetic.
        assert_eq!(answer(&[&fixed(1.5), &fixed(0.25), &esc(10)]), 1.75);
    }

    #[test]
    fn arithmetic_errors_are_typed() {
        let esc = |code: u8| vec![12, code];
        let with_zero = program(&[&n(1), &n(0), &esc(12)]);
        assert_eq!(run(&with_zero), Err(Invalid)); // division by zero
        assert_eq!(run(&esc(10)), Err(Invalid)); // add on an empty stack
        assert_eq!(run(&program(&[&n(5), &n(9), &esc(30)])), Err(Invalid)); // roll past the stack
        assert_eq!(run(&program(&[&n(5), &n(-1), &esc(30)])), Err(Invalid));
        // Repeated squaring overflows to infinity instead of propagating it.
        let mut overflow = n(30000);
        for _ in 0..8 {
            overflow.extend([12, 27, 12, 24]);
        }
        assert_eq!(run(&overflow), Err(Invalid));
        // rmoveto needs two operands.
        assert_eq!(run(&op(&[5], &[21])), Err(Invalid));
    }

    #[test]
    fn hints_only_decide_the_mask_length() {
        // Two stems (one explicit, one implied by the hintmask), one mask byte.
        let charstring = program(&[
            &op(&[10, 20], &[18]), // hstemhm
            &op(&[30, 40], &[19]), // hintmask with an implied vstemhm
            &[0xc0],               // mask byte: not an operator
            &op(&[5, 5], &[21]),
        ]);
        assert_eq!(first_move(charstring), [5.0, 5.0]);
        // Nine stems need two mask bytes; a leading width is not a stem.
        let stems: Vec<i32> = std::iter::once(700).chain(0..18).collect();
        let charstring = program(&[
            &op(&stems, &[1]),
            &[19, 0xff, 0x80], // hintmask, two bytes
            &op(&[1, 1], &[21]),
        ]);
        assert_eq!(first_move(charstring), [1.0, 1.0]);
        // cntrmask takes the same bytes.
        let charstring = program(&[&op(&[1, 2], &[1]), &[20, 0x80], &op(&[2, 2], &[21])]);
        assert_eq!(first_move(charstring), [2.0, 2.0]);
        // A mask cut off by the end of the charstring is malformed.
        assert_eq!(run(&program(&[&op(&[1, 2], &[1]), &[19]])), Err(Invalid));
        let stems: Vec<i32> = (0..18).collect();
        assert_eq!(
            run(&program(&[&op(&stems, &[1]), &[19, 0xff]])),
            Err(Invalid)
        );
    }

    #[test]
    fn reserved_operators_clear_the_stack() {
        // Reserved operator 2 discards the operands before it, so the
        // moveto sees exactly two and no width.
        let charstring = program(&[&op(&[9, 9, 9], &[2]), &op(&[7, 8], &[21])]);
        assert_eq!(first_move(charstring), [7.0, 8.0]);
        // dotsection is accepted and leaves the stack alone.
        let charstring = program(&[&[12, 0], &op(&[7, 8], &[21])]);
        assert_eq!(first_move(charstring), [7.0, 8.0]);
    }

    #[test]
    fn truncated_numbers_and_escapes_are_malformed() {
        for charstring in [&[28][..], &[28, 0], &[255, 0, 0, 0], &[247], &[251], &[12]] {
            assert_eq!(run(charstring), Err(Invalid), "{charstring:?}");
        }
    }

    #[test]
    fn runaway_arithmetic_is_rejected_before_it_reaches_geometry() {
        // 30000 squared five times is about 1e143: finite, but not a
        // coordinate. It must not survive to be cast to f32 infinity.
        let mut charstring = n(30000);
        for _ in 0..5 {
            charstring.extend([12, 27, 12, 24]); // dup mul
        }
        charstring.extend(op(&[0], &[21]));
        charstring.extend(op(&[1], &[6, ENDCHAR]));
        assert_eq!(run(&charstring), Err(Invalid));
        // Accumulating many large moves stays bounded by the stack size.
        let big: Vec<i32> = vec![30000; 500];
        let charstring = program(&[&op(&big, &[6]), &[ENDCHAR]]);
        assert!(run(&charstring).is_ok());
    }

    #[test]
    fn operand_stack_is_bounded() {
        let full: Vec<u8> = (0..MAX_STACK).flat_map(|_| [139]).collect();
        assert!(run(&full).is_ok());
        let overflow: Vec<u8> = (0..=MAX_STACK).flat_map(|_| [139]).collect();
        assert_eq!(run(&overflow), Err(Invalid));
    }

    #[test]
    fn subroutines_use_bias_and_stay_bounded() {
        let drawing = program(&[&op(&[10, 20], &[21]), &op(&[1, 1], &[5]), &[11]]); // rmoveto rlineto return
        let global = index_bytes(std::slice::from_ref(&drawing));
        let local = index_bytes(&[drawing]);
        let no_components = |_: u8| None;
        let context = Context {
            global_subrs: Index::parse(&global).unwrap(),
            local_subrs: Some(Index::parse(&local).unwrap()),
            seac_component: &no_components,
        };
        // Operand -107 is subroutine 0 with the small-index bias.
        for call in [10u8, 29] {
            let charstring = program(&[&n(-107), &[call, ENDCHAR]]);
            assert_eq!(
                run_with(&context, &charstring).unwrap(),
                [Move([10.0, 20.0]), Line([11.0, 21.0]), Close]
            );
        }
        // Out of range, and a local call with no local subroutines.
        assert_eq!(run_with(&context, &program(&[&n(1), &[10]])), Err(Invalid));
        assert_eq!(
            run_with(&context, &program(&[&n(-108), &[10]])),
            Err(Invalid)
        );
        assert_eq!(run(&program(&[&n(-107), &[10]])), Err(Invalid));

        // Bias grows with the subroutine count.
        assert_eq!(subr_slot(1239, 0), Some(107));
        assert_eq!(subr_slot(1240, 0), Some(1131));
        assert_eq!(subr_slot(33900, 0), Some(32768));
        assert_eq!(subr_slot(0, -108), None);
        assert_eq!(subr_slot(0, i32::MIN), None);

        // Unbounded recursion fails at the nesting limit.
        let recursive = index_bytes(&[program(&[&n(-107), &[10]])]);
        let context = Context {
            global_subrs: empty_index(),
            local_subrs: Some(Index::parse(&recursive).unwrap()),
            seac_component: &no_components,
        };
        assert_eq!(
            run_with(&context, &program(&[&n(-107), &[10]])),
            Err(Invalid)
        );

        // A tree of calls under the depth limit still hits the operator
        // budget: ten calls per level, ten levels.
        let mut subrs: Vec<Vec<u8>> = (1..=9)
            .map(|next| {
                (0..10)
                    .flat_map(|_| program(&[&n(next - 107), &[10]]))
                    .collect()
            })
            .collect();
        subrs.push(vec![11]);
        let tree = index_bytes(&subrs);
        let context = Context {
            global_subrs: empty_index(),
            local_subrs: Some(Index::parse(&tree).unwrap()),
            seac_component: &no_components,
        };
        assert_eq!(
            run_with(&context, &program(&[&n(-107), &[10]])),
            Err(Invalid)
        );
    }

    #[test]
    fn endchar_ends_every_enclosing_subroutine() {
        let ends = index_bytes(&[vec![ENDCHAR]]);
        let no_components = |_: u8| None;
        let context = Context {
            global_subrs: Index::parse(&ends).unwrap(),
            local_subrs: None,
            seac_component: &no_components,
        };
        // Nothing after the call may run.
        let charstring = program(&[
            &op(&[0, 0], &[21]),
            &op(&[5, 5], &[5]),
            &n(-107),
            &[29],
            &op(&[10, 10], &[5]),
        ]);
        assert_eq!(
            run_with(&context, &charstring).unwrap(),
            [Move([0.0, 0.0]), Line([5.0, 5.0]), Close]
        );
    }

    #[test]
    fn endchar_accepts_an_advance_width() {
        let charstring = program(&[
            &op(&[0, 0], &[21]),
            &op(&[5, 5], &[5]),
            &op(&[500], &[ENDCHAR]),
        ]);
        assert_eq!(
            run(&charstring).unwrap(),
            [Move([0.0, 0.0]), Line([5.0, 5.0]), Close]
        );
    }

    fn seac_context<'a>(components: &'a dyn Fn(u8) -> Option<&'a [u8]>) -> Context<'a> {
        Context {
            global_subrs: empty_index(),
            local_subrs: None,
            seac_component: components,
        }
    }

    #[test]
    fn endchar_builds_an_accented_character() {
        let base = program(&[&op(&[0, 0], &[21]), &op(&[10, 0, 0, 10], &[5]), &[ENDCHAR]]);
        let accent = program(&[&op(&[0, 0], &[21]), &op(&[5, 0, 0, 5], &[5]), &[ENDCHAR]]);
        let components = |code: u8| match code {
            65 => Some(&base[..]),
            194 => Some(&accent[..]),
            _ => None,
        };
        let context = seac_context(&components);
        let expected = [
            Move([20.0, 30.0]),
            Line([25.0, 30.0]),
            Line([25.0, 35.0]),
            Close,
            Move([0.0, 0.0]),
            Line([10.0, 0.0]),
            Line([10.0, 10.0]),
            Close,
        ];
        for charstring in [
            op(&[20, 30, 65, 194], &[ENDCHAR]),
            op(&[500, 20, 30, 65, 194], &[ENDCHAR]), // with an advance width
        ] {
            assert_eq!(run_with(&context, &charstring).unwrap(), expected);
        }
        // A missing component, an out-of-range code, or too few operands.
        for charstring in [
            op(&[20, 30, 65, 195], &[ENDCHAR]),
            op(&[20, 30, 65, 300], &[ENDCHAR]),
            op(&[20, 30, 65, -1], &[ENDCHAR]),
            op(&[30, 65, 194], &[ENDCHAR]),
        ] {
            assert_eq!(
                run_with(&context, &charstring),
                Err(Invalid),
                "{charstring:?}"
            );
        }
    }

    #[test]
    fn accents_cannot_nest() {
        let nested = op(&[1, 2, 65, 65], &[ENDCHAR]);
        let components = |_: u8| Some(&nested[..]);
        let context = seac_context(&components);
        assert_eq!(
            run_with(&context, &op(&[1, 2, 65, 65], &[ENDCHAR])),
            Err(Invalid)
        );
    }

    #[test]
    fn components_do_not_inherit_the_callers_hints() {
        // Each component counts its own stems: a one-byte mask in the
        // accent must not be read from a caller that declared nine stems.
        let component = program(&[
            &op(&[1, 2], &[1]),
            &[19, 0x80],
            &op(&[3, 3], &[21]),
            &[ENDCHAR],
        ]);
        let components = |_: u8| Some(&component[..]);
        let context = seac_context(&components);
        let stems: Vec<i32> = (0..18).collect();
        let charstring = program(&[&op(&stems, &[1]), &op(&[0, 0, 65, 66], &[ENDCHAR])]);
        let commands = run_with(&context, &charstring).unwrap();
        assert_eq!(commands.iter().filter(|c| matches!(c, Move(_))).count(), 0);
        // (Both components only declare stems and a moveto, so their empty
        // contours are dropped.)
    }
}
