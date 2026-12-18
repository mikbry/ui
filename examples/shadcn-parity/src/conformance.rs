//! #590: wires this directory's two existing extraction halves into the
//! shared `mikui_conformance` (#591) pin-oracle/extract/gen-tests/
//! track-gaps harness, and produces the component × state × backend
//! coverage table #590 itself asks for.
//!
//! - **Web/DOM backend**: `compare-computed-styles.mjs --export` (#406's
//!   existing real-browser computed-style diff, extended) captures
//!   `mikui-web` vs. a pinned real shadcn/ui render for every
//!   {theme, width, focus} combination this fixture exercises, and commits
//!   the result to `oracle/web-report.json` — see that file's own
//!   `oracle`/`known_gaps`/`shadcn_raw` fields. [`web_report`] turns its
//!   `cases` into a [`mikui_conformance::Report`]; [`web_known_gaps`]
//!   tracks whichever (target, property) gaps that run still finds by hand
//!   (empty as of #647, which fixed the 34 pre-existing button/input/card
//!   gaps this list used to carry — see [`WEB_KNOWN_GAPS`]'s own doc)
//!   (`known-gaps.mjs`'s JS-side copy of the same list — duplicated, not
//!   loaded from the export, since [`mikui_conformance::KnownGaps::new`]
//!   needs `&'static str`, which a JSON-parsed `String` can't provide
//!   without leaking; the two existing #591 consumers — `crates/style/src/
//!   tokens.rs`, `crates/graphics/tests/conformance_known_gaps.rs` — hardcode
//!   their own manifests as Rust literals for the same reason).
//! - **wgpu backend**: `conformance_snapshot` (#577, extended #589) gives
//!   this fixture's real `WgpuTheme`-resolved Button (idle and disabled)/
//!   Card/Text/TextField (idle, invalid, disabled, and really-focused)
//!   colors + font size, with no browser needed to *check* them (only to
//!   have captured the
//!   oracle values this file's `oracle/web-report.json` — the same export
//!   the web backend reads — already committed). [`parse_oklch_to_rgba`]/
//!   [`parse_oklab_to_rgba`] independently re-derive sRGB bytes from the
//!   oracle's own `oklch(...)`/`oklab(...)` strings via the standard
//!   OKLab→linear-sRGB matrix, rather than calling `mikui-graphics`'s own
//!   `oklch_to_color` (private to that crate). **What
//!   this does and doesn't prove**: `getComputedStyle` never exposes
//!   Chrome's own *converted* display bytes for a plain `var(--token)`
//!   color (Chrome passes the `oklch()` function form through unconverted
//!   — confirmed empirically, not assumed), so a match here is evidence
//!   that (a) `WgpuTheme::button_style`/`card`'s variant→token mapping
//!   selects the token shadcn's own pinned recipe actually uses, and (b)
//!   this module's from-scratch oklch→sRGB conversion agrees with
//!   whatever `mikui-graphics`'s own (independently-written, private)
//!   conversion produces, anchored to the oracle's resolved token values —
//!   not that Chrome's internal rasterizer and `mikui-graphics`'s renderer
//!   agree pixel-for-pixel, which neither this test nor `getComputedStyle`
//!   can observe. Most of this fixture's colors are also achromatic
//!   (`C = 0` in every `oklch(L C H)` triplet shadcn's neutral theme
//!   uses); `input-invalid`'s border (`--destructive`,
//!   `oklch(0.577 0.245 27.325)`, added by #589) is the one chromatic
//!   value compared, exercising [`parse_oklch_to_rgba`]'s `cos`/`sin`
//!   path beyond just the `C = 0` reduction the
//!   `white_converts_exactly`/`black_converts_exactly` tests below pin.
//!   Scope is otherwise deliberately narrow: only the values
//!   `conformance_snapshot`'s own module doc promises are compared; every
//!   `TARGETS` entry it can't resolve this way (a disabled control's
//!   dimmed color — CSS `opacity` is invisible to `getComputedStyle`; an
//!   `Input`'s `placeholder` — no `::placeholder` capture to compare
//!   against at all; `card-header`/`card-footer` themselves — no
//!   color/font-size `conformance_snapshot` resolves at all for those
//!   rows; `ScrollArea` — no theme resolution for that `NodeKind` at all,
//!   outside #589's own spec) is still given an explicit
//!   [`mikui_conformance::Outcome::Unsupported`] case rather than left out
//!   of the [`Report`] entirely — the same "enumerable, not silently
//!   absent" discipline #590 itself asks for. `Input`/`Outline`-button
//!   fill *is* compared in every theme now ([`parse_rgba_to_rgba`] reads
//!   light theme's real `Input`'s literal `rgba(0, 0, 0, 0)` — "no paint
//!   at all" — and two fully transparent colors with different RGB count
//!   as equal, since they paint identically; [`parse_oklab_to_rgba`] reads
//!   dark theme's raw `oklab()` tint for both controls), surfacing two
//!   real, pre-existing `WGPU_KNOWN_GAPS` findings instead — both already
//!   named in `theme.rs`'s own doc comments, both from
//!   `ButtonVariant::Outline`'s `idle_fill` sharing its exact formula with
//!   `TextField`'s own `InputStyle::fill` (`input_resolve`): light theme's
//!   `input_idle_fill_opacity = 0.0` deliberately collapses that formula
//!   to fully transparent — exactly matching shadcn's real light `Input`
//!   (no background at all), but *not* its real light `Outline` button
//!   (an opaque `bg-background`, not transparent); and dark theme's alpha
//!   is `linear_alpha_for_srgb_blend`'s deliberate rendering-space
//!   compensation, not an imprecision — the same category of deliberate
//!   divergence as `Card`'s own dark-mode fill alpha, just lower for both
//!   controls there.
//!
//! Item 4 of #590 ("reserve LLM/vision judgment for genuinely subjective
//! calls") needs no code here: every check above is a deterministic
//! numeric/string comparison against a pinned oracle, so there is no
//! subjective call for a model to make in the first place.

use mikui_conformance::{CaseResult, KnownGaps, Oracle, Outcome, Report};
use mikui_core::components::Mikui;
use mikui_graphics::conformance::{conformance_snapshot, ConformanceInteractionState};
use mikui_graphics::theme::{BadgeSize, BadgeVariant, WgpuTheme};
use mikui_graphics::walker::WgpuLeafMeasure;
use mikui_layout::Size as LayoutSize;
use mikui_runtime::snapshot::{KindSnapshot, Rgba};
use mikui_text::BitmapTextSystem;

use crate::{buttons, card, dark_theme, inputs, light_theme};

/// The pinned real shadcn/ui reference every check in this module compares
/// against — see README.md's "Pinned reference" section. Shared with
/// `compare-computed-styles.mjs`'s own `SHADCN_PIN` constant (duplicated,
/// not loaded from the export — see this module's own doc for why).
const SHADCN_ORACLE: Oracle = Oracle {
    id: "shadcn-ui",
    version: "shadcn-ui/ui@0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4",
    source: "examples/shadcn-parity/oracle/web-report.json (captured by compare-computed-styles.mjs --export)",
};

// --- Web/DOM backend ----------------------------------------------------

#[derive(serde::Deserialize)]
struct ExportedCase {
    case_id: String,
    outcome: String,
    detail: Option<String>,
}

#[derive(serde::Deserialize)]
struct ExportedReport {
    cases: Vec<ExportedCase>,
    /// `Object.entries(KNOWN_GAPS)` from `known-gaps.mjs`, round-tripped
    /// through the export so [`known_gaps_mjs_matches_its_rust_mirror`]
    /// can assert this file's own [`WEB_KNOWN_GAPS`] hasn't drifted from
    /// it — nothing else *reads* this field (see this module's own doc
    /// for why [`WEB_KNOWN_GAPS`] is a separate Rust-literal list rather
    /// than being built from it directly).
    known_gaps: Vec<(String, String)>,
    shadcn_raw: std::collections::BTreeMap<
        String,
        std::collections::BTreeMap<String, std::collections::BTreeMap<String, String>>,
    >,
}

fn load_export() -> ExportedReport {
    let json = include_str!("../oracle/web-report.json");
    serde_json::from_str(json)
        .expect("oracle/web-report.json must parse as compare-computed-styles.mjs's export shape")
}

/// The web/DOM backend's [`Report`], built from `oracle/web-report.json`'s
/// `cases` — one per (combo, target, property) comparable pair `#406`'s
/// capture produced. No browser needed to build this: the comparison
/// already happened when `--export` wrote the file; this just replays it
/// through the shared harness.
fn web_report() -> Report {
    let cases = load_export()
        .cases
        .into_iter()
        .map(|c| match c.outcome.as_str() {
            "pass" => CaseResult::pass(c.case_id),
            "fail" => CaseResult::fail(c.case_id, c.detail.unwrap_or_default()),
            other => panic!("oracle/web-report.json: unknown outcome {other:?}"),
        })
        .collect();
    Report::new(SHADCN_ORACLE, cases)
}

/// The (target, property) gaps `oracle/web-report.json` is expected to
/// still show as failing — `known-gaps.mjs`'s Rust-side mirror (see this
/// module's own doc for why it's not loaded from the export). Re-run
/// `node examples/shadcn-parity/compare-computed-styles.mjs --export
/// examples/shadcn-parity/oracle/web-report.json` (after `./build.sh`) to
/// refresh the committed oracle; [`KnownGaps::check`] fails loudly if that
/// refresh fixes a gap without this list being trimmed to match (a *stale*
/// gap), or finds a new, unlisted failure (a real regression). Raw
/// `(case_id, reason)` entries rather than a ready-built [`KnownGaps`],
/// so the coverage-table grid below can also ask "is this case_id a known
/// gap" per cell — something [`KnownGaps`]'s own `check` doesn't expose a
/// lookup for — from the same list [`web_known_gaps`] checks against.
///
/// Empty as of #647, which fixed all 34 pre-existing button/input/card
/// gaps this list used to carry (line-height/padding on `.btn.parity-btn`,
/// `shadow-xs`/`dark:bg-input/30` on `.text-field`, `.card`'s `rounded-xl`
/// radius) — add an entry here only for a newly-diagnosed, not-yet-fixed
/// gap, in lockstep with `known-gaps.mjs`.
const WEB_KNOWN_GAPS: &[(&str, &str)] = &[];

fn web_known_gaps() -> KnownGaps {
    KnownGaps::new(WEB_KNOWN_GAPS.iter().copied())
}

/// Mirrors `known-gaps.mjs`'s `Object.keys(KNOWN_GAPS)` against
/// [`WEB_KNOWN_GAPS`]'s own `case_id`s via the export's round-tripped
/// `known_gaps` field — nothing else keeps the JS manifest (read by a
/// human watching a manual `compare-computed-styles.mjs` run) and this
/// Rust mirror (which actually enforces the check) in sync, so a gap
/// added or removed in just one of them would otherwise go unnoticed.
#[test]
fn web_known_gaps_matches_known_gaps_mjs() {
    let export = load_export();
    let mut from_export: Vec<&str> = export
        .known_gaps
        .iter()
        .map(|(id, _)| id.as_str())
        .collect();
    from_export.sort_unstable();
    let mut from_rust: Vec<&str> = WEB_KNOWN_GAPS.iter().map(|(id, _)| *id).collect();
    from_rust.sort_unstable();
    assert_eq!(
        from_export, from_rust,
        "known-gaps.mjs and WEB_KNOWN_GAPS (src/conformance.rs) have drifted apart"
    );
}

#[test]
fn web_backend_matches_its_known_gaps_manifest_exactly() {
    let report = web_report();
    if let Err(err) = web_known_gaps().check(&report) {
        panic!(
            "web backend's shadcn-ui conformance report has unexpected gaps:\n{err}\n\n\
             full coverage table:\n{}",
            report.coverage_table()
        );
    }
}

// --- wgpu backend --------------------------------------------------------

/// Converts a CSS `oklch(L C H)` / `oklch(L C H / A)` string — Chrome's own
/// `getComputedStyle` serialization for this fixture's pinned shadcn/ui
/// reference, as captured in `oracle/web-report.json`'s `shadcn_raw` — into
/// the same byte-rounded [`Rgba`] shape [`conformance_snapshot`] reports.
/// Implements the standard OKLab→linear-sRGB matrix (Björn Ottosson's
/// reference conversion, the one CSS Color 4 itself cites) directly, rather
/// than calling `mikui-graphics`'s own `oklch_to_color` (private to that
/// crate) — see this module's own doc comment for exactly what a match
/// below does and doesn't prove.
fn parse_oklch_to_rgba(raw: &str) -> Option<Rgba> {
    let inner = raw.strip_prefix("oklch(")?.strip_suffix(')')?;
    let (triplet, alpha_part) = match inner.split_once('/') {
        Some((t, a)) => (t.trim(), Some(a.trim())),
        None => (inner.trim(), None),
    };
    let mut parts = triplet.split_whitespace();
    let l: f64 = parts.next()?.parse().ok()?;
    let c: f64 = parts.next()?.parse().ok()?;
    let h: f64 = parts.next()?.parse().ok()?;
    let a = parse_alpha_part(alpha_part)?;

    let h_rad = h.to_radians();
    let oklab_a = c * h_rad.cos();
    let oklab_b = c * h_rad.sin();

    Some(oklab_to_rgba(l, oklab_a, oklab_b, a))
}

/// `oklab(L a b[ / A])` (#589) — the browser's own raw, uncomposited form
/// for a color with an alpha channel that doesn't round-trip cleanly
/// through `oklch()`'s polar notation (confirmed against the committed
/// oracle: `button-outline`'s `backgroundColor` in dark mode). Cartesian
/// `a`/`b` need no `cos`/`sin` step — otherwise the same pipeline as
/// [`parse_oklch_to_rgba`], which is why that function delegates to
/// [`oklab_to_rgba`] too, rather than duplicating it.
fn parse_oklab_to_rgba(raw: &str) -> Option<Rgba> {
    let inner = raw.strip_prefix("oklab(")?.strip_suffix(')')?;
    let (triplet, alpha_part) = match inner.split_once('/') {
        Some((t, a)) => (t.trim(), Some(a.trim())),
        None => (inner.trim(), None),
    };
    let mut parts = triplet.split_whitespace();
    let l: f64 = parts.next()?.parse().ok()?;
    let oklab_a: f64 = parts.next()?.parse().ok()?;
    let oklab_b: f64 = parts.next()?.parse().ok()?;
    let a = parse_alpha_part(alpha_part)?;

    Some(oklab_to_rgba(l, oklab_a, oklab_b, a))
}

fn parse_alpha_part(alpha_part: Option<&str>) -> Option<f64> {
    match alpha_part {
        Some(p) => match p.strip_suffix('%') {
            Some(pct) => pct.parse::<f64>().ok().map(|v| v / 100.0),
            None => p.parse().ok(),
        },
        None => Some(1.0),
    }
}

/// The OKLab→linear-sRGB→gamma-encoded-sRGB pipeline shared by
/// [`parse_oklch_to_rgba`] (after its own polar→Cartesian `cos`/`sin`
/// step) and [`parse_oklab_to_rgba`] (already Cartesian).
fn oklab_to_rgba(l: f64, oklab_a: f64, oklab_b: f64, a: f64) -> Rgba {
    let l_ = l + 0.3963377774 * oklab_a + 0.2158037573 * oklab_b;
    let m_ = l - 0.1055613458 * oklab_a - 0.0638541728 * oklab_b;
    let s_ = l - 0.0894841775 * oklab_a - 1.2914855480 * oklab_b;

    let l3 = l_.powi(3);
    let m3 = m_.powi(3);
    let s3 = s_.powi(3);

    let linear_r = 4.0767416621 * l3 - 3.3077115913 * m3 + 0.2309699292 * s3;
    let linear_g = -1.2684380046 * l3 + 2.6097574011 * m3 - 0.3413193965 * s3;
    let linear_b = -0.0041960863 * l3 - 0.7034186147 * m3 + 1.7076147010 * s3;

    fn gamma_encode(c: f64) -> f64 {
        let c = c.max(0.0);
        if c <= 0.0031308 {
            12.92 * c
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        }
    }
    let channel =
        |linear: f64| -> u8 { (gamma_encode(linear).clamp(0.0, 1.0) * 255.0).round() as u8 };

    Rgba {
        r: channel(linear_r),
        g: channel(linear_g),
        b: channel(linear_b),
        a: (a.clamp(0.0, 1.0) * 255.0).round() as u8,
    }
}

/// `rgba(r, g, b, a)` (#589) — Chrome's own `getComputedStyle` serialization
/// for a color with no OKLab/OKLCH form at all (confirmed against the
/// committed oracle: light theme's real `Input` paints no background at
/// all, `rgba(0, 0, 0, 0)`, not an `oklch()`/`oklab()` value — light
/// theme's `Outline`-button fill, by contrast, is `oklch(1 0 0)`, an
/// opaque white [`parse_oklch_to_rgba`] already handles). `r`/`g`/`b` are
/// already final 0-255 sRGB bytes here (unlike the two OKLab-family
/// parsers above, this needs no color-space conversion), and `a` is the
/// same `0.0..=1.0` fraction [`parse_alpha_part`] already understands.
fn parse_rgba_to_rgba(raw: &str) -> Option<Rgba> {
    // Also accepts the opaque `rgb(r, g, b)` form (#407: the destructive
    // badge's `color` serializes this way; alpha defaults to 1).
    let inner = raw
        .strip_prefix("rgba(")
        .or_else(|| raw.strip_prefix("rgb("))?
        .strip_suffix(')')?;
    let mut parts = inner.split(',').map(str::trim);
    let r: u8 = parts.next()?.parse().ok()?;
    let g: u8 = parts.next()?.parse().ok()?;
    let b: u8 = parts.next()?.parse().ok()?;
    let a = parse_alpha_part(parts.next())?;
    Some(Rgba {
        r,
        g,
        b,
        a: (a.clamp(0.0, 1.0) * 255.0).round() as u8,
    })
}

fn parse_px(raw: &str) -> Option<f32> {
    raw.strip_suffix("px")?.parse().ok()
}

/// One theme's worth of [`CaseResult`]s: `button-default`/`button-outline`/
/// `button-disabled`/`button-focus-target` fill/border/text/font-size (per
/// [`conformance_snapshot`]'s own documented scope — #589 added disabled
/// and `TextField`), `Card` idle fill/border, and `input-default`/
/// `input-disabled`/`input-invalid`/`input-focus-target` fill/border/text/
/// font-size, each checked against `theme_name`'s own `shadcn_raw`
/// capture. Button/Card properties read the `*-desktop-button` combo (none
/// of them vary by viewport width, and that combo is the one where the
/// *button* row's own fourth button is really keyboard-focused);
/// input-row properties read the separate `*-desktop-input` combo instead
/// — `compare-computed-styles.mjs` only ever focuses one row's fourth
/// control per page load (`?focus=button` xor `?focus=input`), so
/// `input-focus-target`'s real focused chrome (the `border-ring` switch)
/// only shows up in `*-desktop-input`'s own capture, not `*-desktop-button`'s
/// (verified against the committed `oracle/web-report.json`: in the
/// `-button` combo `input-focus-target`'s `borderTopColor` is the same
/// idle value every other input reports; in the `-input` combo it's the
/// real `--ring` token).
fn wgpu_cases_for_theme(theme_name: &str, theme: &WgpuTheme) -> Vec<CaseResult> {
    let mut app = Mikui::new()
        .child(buttons(true))
        .child(card(true))
        .child(inputs(true));
    // #589: `TextField` focus is tree state (`AppTree::focused_text_field`),
    // not a `ConformanceInteractionState` opt-in (see `conformance.rs`'s
    // own "Interaction state" doc section) — focus the input row's own
    // fourth field here, mirroring `shadcn.html`/`mikui.html`'s
    // `?focus=input` behavior, so `input-focus-target`'s snapshot reflects
    // its real focused chrome.
    let focus_target_field_id = app
        .tree()
        .nodes()
        .find(|node| {
            matches!(
                &node.kind,
                mikui_runtime::NodeKind::TextField(f) if f.placeholder == "Keyboard focus"
            )
        })
        .expect("fixture has a Keyboard-focus TextField")
        .id;
    app.tree_mut().focus_text_field(focus_target_field_id);

    let text_system = BitmapTextSystem::new();
    let measure = WgpuLeafMeasure {
        theme,
        text_system: &text_system,
        slug_font_id: None,
        slug_font_id_bold: None,
        slug_font_id_medium: None,
        viewport_width: 1280.0,
    };
    let mut snapshot = conformance_snapshot(
        app.tree(),
        LayoutSize::new(1280.0, 800.0),
        &measure,
        ConformanceInteractionState::default(),
    );

    let mut default_btn = None;
    let mut outline_btn = None;
    let mut disabled_btn = None;
    let mut focus_target_btn = None;
    let mut cancel_btn = None;
    let mut invite_btn = None;
    let mut card_theme = None;
    let mut card_title_theme = None;
    let mut card_description_theme = None;
    let mut card_content_theme = None;
    let mut input_default_theme = None;
    let mut input_disabled_theme = None;
    let mut input_invalid_theme = None;
    let mut input_focus_target_theme = None;
    snapshot.for_each_node_mut(&mut |node| match &node.kind {
        KindSnapshot::Button { label, .. } if label == "Default" => default_btn = node.theme,
        KindSnapshot::Button { label, .. } if label == "Outline" => outline_btn = node.theme,
        KindSnapshot::Button { label, .. } if label == "Disabled" => disabled_btn = node.theme,
        KindSnapshot::Button { label, .. } if label == "Keyboard focus" => {
            focus_target_btn = node.theme
        }
        // The card footer's own two buttons (#589: these labels don't
        // collide with `buttons()`'s own four above, so matching them
        // needs no extra disambiguation).
        KindSnapshot::Button { label, .. } if label == "Cancel" => cancel_btn = node.theme,
        KindSnapshot::Button { label, .. } if label == "Invite" => invite_btn = node.theme,
        KindSnapshot::Card => card_theme = node.theme,
        // Matched by content, the same way `default_btn`/`outline_btn`
        // above match by label — `card()`'s own fixture text, verbatim.
        KindSnapshot::Text { content, .. } if content == "Team members" => {
            card_title_theme = node.theme
        }
        KindSnapshot::Text { content, .. } if content == "Invite teammates to collaborate." => {
            card_description_theme = node.theme
        }
        KindSnapshot::Text { content, .. } if content == "3 members \u{b7} 2 pending invites" => {
            card_content_theme = node.theme
        }
        // Matched by `inputs()`'s own fixture classes (each unique, so a
        // plain `contains` can't cross-match another row).
        KindSnapshot::TextField { .. } if node.class.contains("parity-input-default") => {
            input_default_theme = node.theme
        }
        KindSnapshot::TextField { .. } if node.class.contains("parity-input-disabled") => {
            input_disabled_theme = node.theme
        }
        KindSnapshot::TextField { .. } if node.class.contains("parity-input-invalid") => {
            input_invalid_theme = node.theme
        }
        KindSnapshot::TextField { .. } if node.class.contains("parity-input-focus-target") => {
            input_focus_target_theme = node.theme
        }
        _ => {}
    });
    let default_btn = default_btn.expect("fixture has a Default button");
    let outline_btn = outline_btn.expect("fixture has an Outline button");
    let disabled_btn = disabled_btn.expect("fixture has a Disabled button");
    let focus_target_btn = focus_target_btn.expect("fixture has a Keyboard-focus button");
    let cancel_btn = cancel_btn.expect("card footer has a Cancel button");
    let invite_btn = invite_btn.expect("card footer has an Invite button");
    let card_theme = card_theme.expect("fixture has a Card");
    let card_title_theme = card_title_theme.expect("fixture has a card title Text node");
    let card_description_theme =
        card_description_theme.expect("fixture has a card description Text node");
    let card_content_theme = card_content_theme.expect("fixture has a card content Text node");
    let input_default_theme = input_default_theme.expect("fixture has a default TextField");
    let input_disabled_theme = input_disabled_theme.expect("fixture has a disabled TextField");
    let input_invalid_theme = input_invalid_theme.expect("fixture has an invalid TextField");
    let input_focus_target_theme =
        input_focus_target_theme.expect("fixture has a Keyboard-focus TextField");

    let export = load_export();
    let shadcn_button = &export.shadcn_raw[&format!("{theme_name}-desktop-button")];
    let shadcn_input = &export.shadcn_raw[&format!("{theme_name}-desktop-input")];
    // #589: a few properties (e.g. `button-outline`'s dark-mode
    // `backgroundColor`) come back as a raw `oklab(L a b[ / A])` rather
    // than `oklch(...)` — the browser's own uncomposited form for a color
    // whose alpha doesn't round-trip through the polar notation — and a few
    // others (light theme's `Input` fill: no background paint at all) come
    // back as a literal `rgba(0, 0, 0, 0)` instead of either OKLab form.
    // Try all three.
    let shadcn_rgba_of = |raw: &str| -> Rgba {
        parse_oklch_to_rgba(raw)
            .or_else(|| parse_oklab_to_rgba(raw))
            .or_else(|| parse_rgba_to_rgba(raw))
            .unwrap_or_else(|| panic!("not an oklch()/oklab()/rgba() value: {raw:?}"))
    };
    let shadcn_rgba_button =
        |target: &str, prop: &str| -> Rgba { shadcn_rgba_of(&shadcn_button[target][prop]) };
    let shadcn_px_button = |target: &str, prop: &str| -> f32 {
        let raw = &shadcn_button[target][prop];
        parse_px(raw).unwrap_or_else(|| panic!("{target}/{prop}: not a px value: {raw:?}"))
    };
    let shadcn_rgba_input =
        |target: &str, prop: &str| -> Rgba { shadcn_rgba_of(&shadcn_input[target][prop]) };
    let shadcn_px_input = |target: &str, prop: &str| -> f32 {
        let raw = &shadcn_input[target][prop];
        parse_px(raw).unwrap_or_else(|| panic!("{target}/{prop}: not a px value: {raw:?}"))
    };

    let id = |suffix: &str| format!("wgpu/{theme_name}/{suffix}");
    let mut cases = Vec::new();

    // #589: a fully transparent color paints identically regardless of its
    // RGB channels, so two `a: 0` colors with different RGB (e.g. light
    // theme's `input-default/fill`: this renderer's own near-zero-alpha
    // `Input` tint, `Rgba { r: 229, g: 229, b: 229, a: 0 }`, vs. shadcn's
    // real "no paint at all" `rgba(0, 0, 0, 0)`) are not a real mismatch.
    let color_case = |case_id: String, actual: Rgba, expected: Rgba| {
        if actual == expected || (actual.a == 0 && expected.a == 0) {
            CaseResult::pass(case_id)
        } else {
            CaseResult::fail(
                case_id,
                format!("conformance_snapshot {actual:?} vs shadcn/ui oracle {expected:?}"),
            )
        }
    };
    let font_size_case = |case_id: String, actual: f32, expected: f32| {
        if (actual - expected).abs() < 0.01 {
            CaseResult::pass(case_id)
        } else {
            CaseResult::fail(
                case_id,
                format!("conformance_snapshot {actual}px vs shadcn/ui oracle {expected}px"),
            )
        }
    };
    // #589: a disabled control's `opacity-50` dimming is a CSS *compositing*
    // effect — `getComputedStyle` reports the same pre-opacity
    // backgroundColor/color/borderTopColor an enabled control would
    // (verified against the committed oracle: `button-disabled`'s values
    // are byte-identical to `button-default`'s), while `conformance_snapshot`
    // now reports the real, already-dimmed color `render_button`/
    // `render_text_field` actually paint. Comparing them would be a false
    // regression, not a real one, so these stay `Unsupported` with this
    // shared, accurate reason instead.
    let unsupported_disabled_color = |case_id: String| {
        CaseResult::unsupported(
            case_id,
            "the browser's computed style for a disabled control reports the same \
             pre-opacity color an enabled one would (`opacity` is a compositing \
             effect getComputedStyle never reflects), while conformance_snapshot \
             reports the real, already-dimmed color render_button/render_text_field \
             actually paint — not a comparable pair (#589)",
        )
    };
    // #589: every theme's raw oracle value for this property parses now
    // (light: a literal `rgba(0, 0, 0, 0)` — real shadcn's `Input` paints
    // no background at all there; dark: the same raw, uncomposited
    // near-zero-alpha `oklab()` tint the Outline button's dark-mode fill
    // is). `InputStyle::fill` shares its exact formula with
    // `ButtonVariant::Outline`'s own `idle_fill` (`theme.rs`'s doc comment
    // on that variant), including `input_idle_fill_opacity` (light: `0.0`,
    // collapsing this to fully transparent — matching shadcn's own light
    // `Input` exactly) and `linear_alpha_for_srgb_blend` (dark: a
    // deliberately lower alpha than shadcn's own raw CSS value). So a real
    // comparison here lands in the same bucket as the Outline button's:
    // either a genuine pass or a known gap, found by actually running the
    // case, not guessed.
    let input_fill_case =
        |case_id: String, actual: Rgba, raw: &str| color_case(case_id, actual, shadcn_rgba_of(raw));
    // #589: `compare-computed-styles.mjs` only captures `getComputedStyle`
    // on the real element, never on its `::placeholder` pseudo-element — the
    // oracle export simply has no comparable value here at all, enabled or
    // disabled alike, so this is a missing-fixture-data gap, not a
    // conformance_snapshot ancestor-state one.
    let unsupported_placeholder = |case_id: String| {
        CaseResult::unsupported(
            case_id,
            "the oracle export never captures getComputedStyle on the ::placeholder \
             pseudo-element — there is no comparable value to check \
             TextField's new placeholder color against here (#589)",
        )
    };

    cases.push(color_case(
        id("button-default/fill"),
        default_btn.fill.expect("enabled button has idle fill"),
        shadcn_rgba_button("button-default", "backgroundColor"),
    ));
    cases.push(color_case(
        id("button-default/text"),
        default_btn.text.expect("enabled button has idle label"),
        shadcn_rgba_button("button-default", "color"),
    ));
    cases.push(font_size_case(
        id("button-default/font-size"),
        default_btn
            .font_size_px
            .expect("enabled button has a label font size"),
        shadcn_px_button("button-default", "fontSize"),
    ));

    cases.push(color_case(
        id("button-outline/border"),
        outline_btn.border.expect("enabled button has idle border"),
        shadcn_rgba_button("button-outline", "borderTopColor"),
    ));
    cases.push(color_case(
        id("button-outline/text"),
        outline_btn.text.expect("enabled button has idle label"),
        shadcn_rgba_button("button-outline", "color"),
    ));
    cases.push(font_size_case(
        id("button-outline/font-size"),
        outline_btn
            .font_size_px
            .expect("enabled button has a label font size"),
        shadcn_px_button("button-outline", "fontSize"),
    ));
    // #589: `button_style`'s idle_fill is the raw, declared paint color
    // `render_button` paints (not a value composited against a backdrop —
    // `button_style` itself takes no backdrop parameter; see
    // `conformance_snapshot_resolves_a_hovered_buttons_built_in_active_colors_only_when_opted_in`'s
    // own `idle_theme.fill == to_rgba(style.idle_fill)` assertion for
    // proof), and shadcn's own backgroundColor is reported the same
    // uncomposited way (`oklch(1 0 0)` in light, the raw `oklab(1 0 0 / 0.045)`
    // tint in dark — `shadcn_rgba_of` parses either) — both sides are the
    // same kind of value, genuinely comparable.
    cases.push(color_case(
        id("button-outline/fill"),
        outline_btn.fill.expect("enabled button has idle fill"),
        shadcn_rgba_button("button-outline", "backgroundColor"),
    ));

    // #589: `button-disabled`'s font size is unaffected by opacity, so it's
    // genuinely comparable; its colors are not (see `unsupported_disabled_color`).
    cases.push(font_size_case(
        id("button-disabled/font-size"),
        disabled_btn
            .font_size_px
            .expect("disabled button has a label font size"),
        shadcn_px_button("button-disabled", "fontSize"),
    ));
    for prop in ["fill", "border", "text"] {
        cases.push(unsupported_disabled_color(id(&format!(
            "button-disabled/{prop}"
        ))));
    }

    // #589: `button-focus-target`'s font size is unaffected by focus;
    // `render_button` paints no `focus:` color override at all (only a
    // ring, outside `ResolvedTheme`'s own fields — see `conformance.rs`'s
    // "Interaction state" doc section), so its colors stay `Unsupported`
    // even though a `TextField`'s equivalent (`input-focus-target`, below)
    // is now resolvable.
    cases.push(font_size_case(
        id("button-focus-target/font-size"),
        focus_target_btn
            .font_size_px
            .expect("focus-target button has a label font size"),
        shadcn_px_button("button-focus-target", "fontSize"),
    ));
    for prop in ["fill", "border", "text"] {
        cases.push(CaseResult::unsupported(
            id(&format!("button-focus-target/{prop}")),
            "render_button paints no focus: color override at all — only a focus ring, \
             outside ResolvedTheme's own fields (see conformance.rs's \"Interaction state\" \
             doc section) — so there is nothing for conformance_snapshot to extract and \
             compare against shadcn's real focus-visible:border-ring switch here (#589)",
        ));
    }

    cases.push(color_case(
        id("card/fill"),
        card_theme.fill.expect("card has idle fill"),
        shadcn_rgba_button("card", "backgroundColor"),
    ));
    cases.push(color_case(
        id("card/border"),
        card_theme.border.expect("card has idle border"),
        shadcn_rgba_button("card", "borderTopColor"),
    ));

    cases.push(color_case(
        id("card-title/text"),
        card_title_theme.text.expect("Text node has a color"),
        shadcn_rgba_button("card-title", "color"),
    ));
    cases.push(font_size_case(
        id("card-title/font-size"),
        card_title_theme
            .font_size_px
            .expect("Text node has a font size"),
        shadcn_px_button("card-title", "fontSize"),
    ));
    cases.push(color_case(
        id("card-description/text"),
        card_description_theme.text.expect("Text node has a color"),
        shadcn_rgba_button("card-description", "color"),
    ));
    cases.push(font_size_case(
        id("card-description/font-size"),
        card_description_theme
            .font_size_px
            .expect("Text node has a font size"),
        shadcn_px_button("card-description", "fontSize"),
    ));
    cases.push(color_case(
        id("card-content/text"),
        card_content_theme.text.expect("Text node has a color"),
        shadcn_rgba_button("card-content", "color"),
    ));
    cases.push(font_size_case(
        id("card-content/font-size"),
        card_content_theme
            .font_size_px
            .expect("Text node has a font size"),
        shadcn_px_button("card-content", "fontSize"),
    ));

    // #589: `TextField` idle colors + font size are now resolvable —
    // `fill` stays `Unsupported` (shadcn's real Input paints no background
    // at all; see `unsupported_input_fill`).
    cases.push(color_case(
        id("input-default/text"),
        input_default_theme
            .text
            .expect("TextField has idle text color"),
        shadcn_rgba_input("input-default", "color"),
    ));
    cases.push(color_case(
        id("input-default/border"),
        input_default_theme
            .border
            .expect("TextField has idle border"),
        shadcn_rgba_input("input-default", "borderTopColor"),
    ));
    cases.push(font_size_case(
        id("input-default/font-size"),
        input_default_theme
            .font_size_px
            .expect("TextField has a font size"),
        shadcn_px_input("input-default", "fontSize"),
    ));
    cases.push(input_fill_case(
        id("input-default/fill"),
        input_default_theme.fill.expect("TextField has idle fill"),
        &shadcn_input["input-default"]["backgroundColor"],
    ));
    cases.push(unsupported_placeholder(id("input-default/placeholder")));

    // #589: font size is unaffected by opacity; colors are not (same
    // reasoning as `button-disabled` above).
    cases.push(font_size_case(
        id("input-disabled/font-size"),
        input_disabled_theme
            .font_size_px
            .expect("TextField has a font size"),
        shadcn_px_input("input-disabled", "fontSize"),
    ));
    for prop in ["fill", "border", "text"] {
        cases.push(unsupported_disabled_color(id(&format!(
            "input-disabled/{prop}"
        ))));
    }
    cases.push(unsupported_placeholder(id("input-disabled/placeholder")));

    cases.push(color_case(
        id("input-invalid/text"),
        input_invalid_theme
            .text
            .expect("TextField has idle text color"),
        shadcn_rgba_input("input-invalid", "color"),
    ));
    cases.push(color_case(
        id("input-invalid/border"),
        input_invalid_theme
            .border
            .expect("TextField has an invalid border"),
        shadcn_rgba_input("input-invalid", "borderTopColor"),
    ));
    cases.push(font_size_case(
        id("input-invalid/font-size"),
        input_invalid_theme
            .font_size_px
            .expect("TextField has a font size"),
        shadcn_px_input("input-invalid", "fontSize"),
    ));
    cases.push(input_fill_case(
        id("input-invalid/fill"),
        input_invalid_theme
            .fill
            .expect("TextField has an invalid fill"),
        &shadcn_input["input-invalid"]["backgroundColor"],
    ));
    cases.push(unsupported_placeholder(id("input-invalid/placeholder")));

    // #589: really focused (`app.tree_mut().focus_text_field` above), so
    // this reflects `render_text_field`'s real focused chrome — including
    // the `focus-visible:border-ring` switch, read from the `-desktop-input`
    // combo where this row's own fourth field is the one actually focused.
    cases.push(color_case(
        id("input-focus-target/text"),
        input_focus_target_theme
            .text
            .expect("TextField has a text color"),
        shadcn_rgba_input("input-focus-target", "color"),
    ));
    cases.push(color_case(
        id("input-focus-target/border"),
        input_focus_target_theme
            .border
            .expect("TextField has a border"),
        shadcn_rgba_input("input-focus-target", "borderTopColor"),
    ));
    cases.push(font_size_case(
        id("input-focus-target/font-size"),
        input_focus_target_theme
            .font_size_px
            .expect("TextField has a font size"),
        shadcn_px_input("input-focus-target", "fontSize"),
    ));
    cases.push(input_fill_case(
        id("input-focus-target/fill"),
        input_focus_target_theme.fill.expect("TextField has a fill"),
        &shadcn_input["input-focus-target"]["backgroundColor"],
    ));
    cases.push(unsupported_placeholder(id(
        "input-focus-target/placeholder",
    )));

    // #589: the card footer's own `Cancel` (Outline) and `Invite` (Default)
    // buttons are just as resolvable as the standalone `Outline`/`Default`
    // buttons above — their labels don't collide, so matching them needed
    // no disambiguation beyond the two extra match arms above.
    cases.push(color_case(
        id("card-footer-cancel (button, outline)/border"),
        cancel_btn.border.expect("Cancel button has idle border"),
        shadcn_rgba_button("card-footer-cancel (button, outline)", "borderTopColor"),
    ));
    cases.push(color_case(
        id("card-footer-cancel (button, outline)/text"),
        cancel_btn.text.expect("Cancel button has idle label"),
        shadcn_rgba_button("card-footer-cancel (button, outline)", "color"),
    ));
    cases.push(font_size_case(
        id("card-footer-cancel (button, outline)/font-size"),
        cancel_btn
            .font_size_px
            .expect("Cancel button has a label font size"),
        shadcn_px_button("card-footer-cancel (button, outline)", "fontSize"),
    ));
    // Same reasoning as the standalone Outline button's fill above: Cancel
    // is also an Outline-variant button, so its `idle_fill` is just as
    // uncomposited, and `shadcn_rgba_of` parses its oracle value the same
    // way (`oklch()` in light, `oklab()` in dark).
    cases.push(color_case(
        id("card-footer-cancel (button, outline)/fill"),
        cancel_btn.fill.expect("Cancel button has idle fill"),
        shadcn_rgba_button("card-footer-cancel (button, outline)", "backgroundColor"),
    ));

    cases.push(color_case(
        id("card-footer-invite (button, default)/fill"),
        invite_btn.fill.expect("Invite button has idle fill"),
        shadcn_rgba_button("card-footer-invite (button, default)", "backgroundColor"),
    ));
    cases.push(color_case(
        id("card-footer-invite (button, default)/text"),
        invite_btn.text.expect("Invite button has idle label"),
        shadcn_rgba_button("card-footer-invite (button, default)", "color"),
    ));
    cases.push(font_size_case(
        id("card-footer-invite (button, default)/font-size"),
        invite_btn
            .font_size_px
            .expect("Invite button has a label font size"),
        shadcn_px_button("card-footer-invite (button, default)", "fontSize"),
    ));

    // Every other `TARGETS` row (`parity-targets.mjs`) this fixture's real
    // fixture tree contains a node for, but `conformance_snapshot` can't
    // resolve a comparable theme value for: `card-header`/`card-footer`
    // themselves (layout-only rows, no color/font-size `conformance_snapshot`
    // resolves at all) and `ScrollArea` (no theme resolution for that
    // `NodeKind` at all — outside #589's own spec, not a quiet deferral).
    // `Unsupported`, not left out of the `Report` entirely, so the coverage
    // table's row for each still shows up instead of looking
    // covered-and-passing by omission.
    for target in ["card-header", "card-footer"] {
        cases.push(CaseResult::unsupported(
            id(target),
            "card-header/card-footer are plain containers (a View, not a themed \
             NodeKind) — conformance_snapshot only themes Button/Card/Text/TextField; a \
             container only ever contributes to its children's ambient cascade, never a \
             theme value of its own",
        ));
    }
    for target in ["scroll-area", "scroll-item (representative)"] {
        cases.push(CaseResult::unsupported(
            id(target),
            "conformance_snapshot has no resolver for ScrollArea's own theme at all — \
             outside #589's spec, not a deferral",
        ));
    }

    // #407: a Badge has no `conformance_snapshot` node kind (it's a `Custom`
    // node with no theme resolver), so its fill is compared straight off
    // `WgpuTheme::badge_style` — the same resolver `components::badge`
    // paints from — against the fixture's already-captured badge
    // backgrounds (previously only the web backend compared them).
    let to_rgba = |c: mikui_graphics::Color| Rgba {
        r: (c.r.clamp(0.0, 1.0) * 255.0).round() as u8,
        g: (c.g.clamp(0.0, 1.0) * 255.0).round() as u8,
        b: (c.b.clamp(0.0, 1.0) * 255.0).round() as u8,
        a: (c.a.clamp(0.0, 1.0) * 255.0).round() as u8,
    };
    // Every badge variant the fixture captures (#407 review: ghost/link
    // included): fill, label color, and border color each get a case, so a
    // transparent-fill variant (outline/ghost/link) still has its visible
    // parts checked.
    for (target, variant) in [
        ("badge-default", BadgeVariant::Default),
        ("badge-secondary", BadgeVariant::Secondary),
        ("badge-destructive", BadgeVariant::Destructive),
        ("badge-outline", BadgeVariant::Outline),
        ("badge-ghost", BadgeVariant::Ghost),
        ("badge-link", BadgeVariant::Link),
    ] {
        let style = theme.badge_style(variant, BadgeSize::Default);
        cases.push(color_case(
            id(&format!("{target}/fill")),
            to_rgba(style.fill),
            shadcn_rgba_button(target, "backgroundColor"),
        ));
        cases.push(color_case(
            id(&format!("{target}/label")),
            to_rgba(style.label_color),
            shadcn_rgba_button(target, "color"),
        ));
        cases.push(color_case(
            id(&format!("{target}/border")),
            to_rgba(style.stroke),
            shadcn_rgba_button(target, "borderTopColor"),
        ));
    }

    cases
}

fn wgpu_report() -> Report {
    let mut cases = wgpu_cases_for_theme("light", &light_theme());
    cases.extend(wgpu_cases_for_theme("dark", &dark_theme()));
    Report::new(SHADCN_ORACLE, cases)
}

/// `card_fill`/`card_border` deliberately diverge from a byte-for-byte
/// `--card`/`--border` token match — `crates/graphics/src/theme.rs`'s own doc
/// comments on `WgpuTheme::light`/`dark` name this directly: a HUD-style
/// floating-panel translucency choice (`card_fill`'s dark-mode alpha 0.92,
/// not shadcn's opaque 1.0) and a hand-picked black/white-alpha-overlay
/// border technique (`card_border`) instead of the `--border`/`--input`
/// token shadcn's real `Card` resolves. #590 turns what was previously
/// only a comment into a machine-checked, enumerable gap. Every
/// `Outcome::Unsupported` case `wgpu_cases_for_theme` emits for a
/// not-yet-resolvable target is *not* listed here: [`KnownGaps::check`]
/// never treats an `Unsupported` case as an unexpected failure (see its
/// own doc comment), so it needs no manifest entry at all.
const WGPU_KNOWN_GAPS: &[(&str, &str)] = &[
    (
        "wgpu/light/badge-outline/label",
        "#407: badge_style's Outline label uses muted_foreground (115,115,115); shadcn's outline badge text is the foreground token (10,10,10)",
    ),
    (
        "wgpu/light/badge-ghost/label",
        "#407: badge_style's Ghost label uses muted_foreground (115,115,115); shadcn's ghost badge text is the foreground token (10,10,10)",
    ),
    (
        "wgpu/dark/badge-secondary/label",
        "#407: WgpuTheme::dark's secondary_foreground carries alpha 245/255 (RGB matches); shadcn paints it opaque",
    ),
    (
        "wgpu/dark/badge-outline/label",
        "#407: badge_style's Outline label uses muted_foreground (161,161,161); shadcn's dark outline badge text is the foreground token (250,250,250)",
    ),
    (
        "wgpu/dark/badge-outline/border",
        "#407: WgpuTheme::dark's `border` token is white at alpha 41/255; shadcn's dark Badge outline border (--border) is alpha 26/255 (10%)",
    ),
    (
        "wgpu/dark/badge-ghost/label",
        "#407: badge_style's Ghost label uses muted_foreground (161,161,161); shadcn's dark ghost badge text is the foreground token (250,250,250)",
    ),
    (
        "wgpu/dark/badge-secondary/fill",
        "#407: WgpuTheme::dark's `secondary` token carries alpha 245/255 (RGB matches \
         shadcn's dark --secondary exactly); shadcn's dark Badge paints it opaque",
    ),
    (
        "wgpu/dark/badge-destructive/fill",
        "#407: shadcn's dark Badge is `dark:bg-destructive/60` (alpha 153/255); \
         WgpuTheme::dark's `destructive` token is alpha 235/255 (RGB matches) — the \
         badge reuses the token verbatim instead of applying the /60 recipe",
    ),
    (
        "wgpu/dark/card/fill",
        "card_fill's dark-mode alpha (0.92) is WgpuTheme::dark's own HUD-panel \
         translucency choice, not shadcn's opaque 1.0 — see theme.rs's doc comment",
    ),
    (
        "wgpu/light/card/border",
        "card_border is a hand-picked black-alpha overlay, not the --border token \
         shadcn's real Card resolves — see theme.rs's doc comment on WgpuTheme::light",
    ),
    (
        "wgpu/dark/card/border",
        "card_border is a hand-picked white-alpha overlay (0.08) close to but not \
         exactly the --border token's own alpha (0.10) — see theme.rs's doc comment \
         on WgpuTheme::dark",
    ),
    (
        "wgpu/dark/input-invalid/border",
        "destructive's dark-mode alpha (0.92) is WgpuTheme::dark's own deliberate choice \
         (theme.rs: \"--destructive: alpha kept at this backend's own 0.92\"), not shadcn's \
         opaque 1.0 — same RGB, different alpha (255,100,103,235 vs 255,100,103,255); #589 \
         is the first case to make TextField's invalid border comparable at all, surfacing \
         a pre-existing WgpuTheme::dark choice, not a new regression",
    ),
    (
        "wgpu/light/button-outline/fill",
        "theme.rs's own ButtonVariant::Outline doc comment already names this: idle_fill \
         deliberately shares its formula with TextField's own InputStyle::fill (#482), \
         including input_idle_fill_opacity, which is 0.0 in light mode — a shortcut \
         treating 'the fill matches the page's own background exactly' as 'fully \
         transparent', correct for a real light Input (shadcn's own recipe really does \
         paint no background there) but not for a real light Outline button (shadcn's \
         own recipe is an opaque `bg-background`, not transparent) — a pre-existing gap \
         that same doc comment already calls out as deliberately deferred (#509), \
         surfaced for the first time by #589 making Outline's fill comparable at all",
    ),
    (
        "wgpu/dark/button-outline/fill",
        "same shared idle_fill/InputStyle::fill formula as the light-theme entry above, \
         but dark mode's input_idle_fill_opacity is 1.0 (no zeroing), so the alpha itself \
         (2/255 vs shadcn's raw CSS 11/255, same RGB 255,255,255) is a deliberate \
         rendering-space choice, not an imprecision: linear_alpha_for_srgb_blend (theme.rs) \
         solves for the lower linear-light alpha this renderer needs to reproduce shadcn's \
         sRGB-composited look under a BlendSpace::Linear target (ADR 0006), which every \
         native WgpuApp mode is — the same category of deliberate dark-mode divergence as \
         Card's 0.92 fill alpha above, just for a different token. button_style itself \
         never branches on BlendSpace the way input_resolve does (#546), so this specific \
         compensation would also be wrong on a BlendSpace::SrgbDirect target — pre-existing \
         staleness relative to #546, not something #589 introduces or fixes",
    ),
    (
        "wgpu/light/card-footer-cancel (button, outline)/fill",
        "the Cancel button is Outline-variant too — same pre-existing, deliberately \
         deferred idle_fill gap as the standalone Outline button's fill above",
    ),
    (
        "wgpu/dark/card-footer-cancel (button, outline)/fill",
        "the Cancel button is Outline-variant too — same linear_alpha_for_srgb_blend \
         rendering-space choice as the standalone Outline button's fill above",
    ),
    (
        "wgpu/dark/input-default/fill",
        "TextField's own InputStyle::fill shares its exact formula with ButtonVariant::\
         Outline's idle_fill (theme.rs's doc comment on that variant), so the same \
         linear_alpha_for_srgb_blend rendering-space choice as the standalone Outline \
         button's fill above applies here too (same RGB 255,255,255, alpha 1/255 vs \
         shadcn's raw CSS 11/255) — theme.rs's own input_resolve doc comment names this \
         explicitly",
    ),
    (
        "wgpu/dark/input-invalid/fill",
        "same InputStyle::fill rendering-space choice as input-default/fill above — invalid \
         state only changes the border/text colors, not the fill recipe",
    ),
    (
        "wgpu/dark/input-focus-target/fill",
        "same InputStyle::fill rendering-space choice as input-default/fill above — focus \
         only changes the border/text colors, not the fill recipe",
    ),
];

fn wgpu_known_gaps() -> KnownGaps {
    KnownGaps::new(WGPU_KNOWN_GAPS.iter().copied())
}

#[test]
fn wgpu_backend_matches_its_known_gaps_manifest_exactly() {
    let report = wgpu_report();
    if let Err(err) = wgpu_known_gaps().check(&report) {
        panic!(
            "wgpu backend's shadcn-ui conformance report has unexpected gaps:\n{err}\n\n\
             full coverage table:\n{}",
            report.coverage_table()
        );
    }
}

// --- Combined component × state × backend coverage table ---------------

/// `parity-targets.mjs`'s `TARGETS` names, in its own declaration order —
/// the component × state rows #590's coverage table needs. Every web
/// `case_id` is `"{row}/{property}"`; every wgpu `case_id`
/// `wgpu_cases_for_theme` emits is `"wgpu/{theme}/{row}"` or
/// `"wgpu/{theme}/{row}/{property}"` — both namespaced so a row's cases
/// can be picked out by prefix (see [`row_cell`]).
const TARGET_ROWS: &[&str] = &[
    "card",
    "card-header",
    "card-title",
    "card-description",
    "card-content",
    "card-footer",
    "card-footer-cancel (button, outline)",
    "card-footer-invite (button, default)",
    "button-default",
    "button-outline",
    "button-disabled",
    "button-focus-target",
    "input-default",
    "input-disabled",
    "input-invalid",
    "input-focus-target",
    "badge-default",
    "badge-secondary",
    "badge-destructive",
    "badge-outline",
    "badge-ghost",
    "badge-link",
    "scroll-area",
    "scroll-item (representative)",
];

/// One row's worst outcome within `cases` (every `CaseResult` whose
/// `case_id` is `row` itself or starts with `"{row}/"`), classified
/// against `known_gaps`: `FAIL` (an unlisted failure — a real
/// regression), `GAP` (every failure for this row is a listed known
/// gap), `PARTIAL` (no failures, but at least one `Unsupported` case and
/// at least one `Pass`), `UNSUPPORTED` (every case for this row is
/// `Unsupported` — nothing here checks this row at all yet), `PASS`
/// (every case passed), or `N/A` (no case at all — this backend's
/// `Report` never produced one for this row, which should not happen for
/// any row/backend pair #590 ships; a cell reading `N/A` is itself a
/// finding, not a gap this function hides).
fn row_cell(row: &str, cases: &[CaseResult], known_gaps: &[(&str, &str)]) -> &'static str {
    let relevant: Vec<&CaseResult> = cases
        .iter()
        .filter(|c| c.case_id == row || c.case_id.starts_with(&format!("{row}/")))
        .collect();
    if relevant.is_empty() {
        return "N/A";
    }
    let (mut fail, mut gap, mut unsupported, mut pass) = (false, false, false, false);
    for c in &relevant {
        match c.outcome {
            Outcome::Fail => {
                if known_gaps.iter().any(|(id, _)| *id == c.case_id) {
                    gap = true;
                } else {
                    fail = true;
                }
            }
            Outcome::Unsupported => unsupported = true,
            Outcome::Pass => pass = true,
        }
    }
    if fail {
        "FAIL"
    } else if gap {
        "GAP"
    } else if unsupported && pass {
        "PARTIAL"
    } else if unsupported {
        "UNSUPPORTED"
    } else {
        "PASS"
    }
}

/// #590's own literal ask: "a coverage table (every component × every
/// state × every backend) so gaps are enumerable rather than discovered by
/// someone happening to look." Rows are [`TARGET_ROWS`] (component +
/// state, e.g. `button-outline`, `input-invalid`); columns are each
/// backend this directory's tooling actually checks. `console` gets an
/// explicit N/A column (no DOM/CSS or GPU scene to extract comparable
/// structured data from), not a silent omission.
fn coverage_table() -> String {
    let web = web_report();
    let wgpu = wgpu_report();

    let mut out = String::new();
    out.push_str("# shadcn/ui parity coverage (#590)\n\n");
    out.push_str(&format!(
        "Oracle: {} {} ({})\n\n",
        web.oracle.id, web.oracle.version, web.oracle.source
    ));
    out.push_str(
        "`web` aggregates every {theme, width, focus} combination `compare-computed-\
         styles.mjs` captures into one cell per row (see \"per-case detail\" below for\n\
         the exact combo/property a FAIL or GAP came from); `wgpu-light`/`wgpu-dark`\n\
         are `conformance_snapshot`'s own per-theme checks (idle, disabled, invalid,\n\
         and focused colors, plus font size — this fixture exercises no hover:/active:\n\
         classes; see mikui-graphics's own conformance_known_gaps.rs for those).\n\n",
    );
    out.push_str("| component / state | web | wgpu-light | wgpu-dark | console |\n");
    out.push_str("|---|---|---|---|---|\n");
    for row in TARGET_ROWS {
        let web_cell = row_cell(row, &web.cases, WEB_KNOWN_GAPS);
        let wgpu_light_cell = row_cell(&format!("wgpu/light/{row}"), &wgpu.cases, WGPU_KNOWN_GAPS);
        let wgpu_dark_cell = row_cell(&format!("wgpu/dark/{row}"), &wgpu.cases, WGPU_KNOWN_GAPS);
        out.push_str(&format!(
            "| {row} | {web_cell} | {wgpu_light_cell} | {wgpu_dark_cell} | N/A |\n"
        ));
    }
    out.push_str(
        "\nN/A (console): mikui-console renders glyphs to a terminal grid, with no \
         DOM/CSS or GPU scene to extract structured layout/theme data from comparable \
         to a browser oracle; tracked as not-yet-covered, not silently omitted.\n",
    );

    out.push_str("\n## per-case detail: web backend (mikui-web DOM)\n\n");
    out.push_str(&per_case_detail(&web));
    out.push_str("\n## per-case detail: wgpu backend (mikui-graphics)\n\n");
    out.push_str(&per_case_detail(&wgpu));
    out
}

/// `Report::coverage_table` (crates/conformance) prints only `case_id` and
/// status — enough for that crate's own diagnostic use, but not for this
/// section's own promise above ("see \"per-case detail\" below for the exact
/// combo/property a FAIL or GAP came from"): a web `case_id` is
/// `"{target}/{property}"` with no combo in it (`buildCases` in
/// compare-lib.mjs emits one case per {theme, width, focus} combo per
/// target/property, all sharing that same `case_id`), so without the
/// `detail` string a FAIL/GAP row's 8 combos are 8 identical-looking lines
/// and every exported mismatch explanation is lost. This renders
/// `case.detail` too — the exact combo and mikui-vs-shadcn values for a web
/// FAIL, or the reason for a wgpu `Unsupported` case — when the case has
/// one (a `Pass` never does). Wrapped in a fenced code block: Markdown
/// collapses a run of lines each starting with just two leading spaces
/// into a single paragraph (two spaces isn't a Markdown indented-code-block
/// or list marker), so without the fence this backend's cases — 2,856 for
/// web alone — would render as one unreadable wall of text instead of one
/// line per case.
fn per_case_detail(report: &Report) -> String {
    let mut out = format!(
        "```\n{} {} ({})\n",
        report.oracle.id, report.oracle.version, report.oracle.source
    );
    for case in &report.cases {
        let status = match case.outcome {
            Outcome::Pass => "PASS",
            Outcome::Fail => "FAIL",
            Outcome::Unsupported => "UNSUPPORTED",
        };
        match &case.detail {
            Some(detail) => out.push_str(&format!("  {status}  {} — {detail}\n", case.case_id)),
            None => out.push_str(&format!("  {status}  {}\n", case.case_id)),
        }
    }
    out.push_str("```\n");
    out
}

/// `oracle/COVERAGE.md` is a committed, checked artifact, not just a
/// printout — regenerating it here and asserting equality is the drift
/// test: a change to either backend's `Report` (a new case, a gap closed,
/// a gap opened) must update the committed file in the same commit, or
/// this fails loudly instead of leaving `COVERAGE.md` to silently rot.
/// Run with `UPDATE_COVERAGE=1` set to write the regenerated table back
/// to `oracle/COVERAGE.md` instead of asserting against it — e.g. after
/// refreshing `oracle/web-report.json` (see README.md's "Conformance
/// harness" section).
#[test]
fn coverage_table_matches_the_committed_artifact() {
    let regenerated = coverage_table();
    if std::env::var_os("UPDATE_COVERAGE").is_some() {
        std::fs::write(
            concat!(env!("CARGO_MANIFEST_DIR"), "/oracle/COVERAGE.md"),
            &regenerated,
        )
        .expect("write oracle/COVERAGE.md");
        return;
    }
    let committed = include_str!("../oracle/COVERAGE.md");
    assert_eq!(
        committed, regenerated,
        "oracle/COVERAGE.md is stale — regenerate with:\n\
         UPDATE_COVERAGE=1 cargo test -p shadcn-parity coverage_table_matches_the_committed_artifact"
    );
}

#[cfg(test)]
mod oklch_conversion_tests {
    use super::*;

    #[test]
    fn rgb_without_alpha_is_opaque() {
        assert_eq!(
            parse_rgba_to_rgba("rgb(255, 255, 255)"),
            Some(Rgba {
                r: 255,
                g: 255,
                b: 255,
                a: 255
            })
        );
        assert_eq!(parse_rgba_to_rgba("rgb(1, 2)"), None);
    }

    #[test]
    fn white_converts_exactly() {
        assert_eq!(
            parse_oklch_to_rgba("oklch(1 0 0)"),
            Some(Rgba {
                r: 255,
                g: 255,
                b: 255,
                a: 255
            })
        );
    }

    #[test]
    fn black_converts_exactly() {
        assert_eq!(
            parse_oklch_to_rgba("oklch(0 0 0)"),
            Some(Rgba {
                r: 0,
                g: 0,
                b: 0,
                a: 255
            })
        );
    }

    #[test]
    fn fractional_alpha_is_read_directly_not_as_a_percent() {
        let rgba = parse_oklch_to_rgba("oklch(1 0 0 / 0.15)").expect("parses");
        assert_eq!(rgba.a, 38); // round(0.15 * 255)
    }

    #[test]
    fn oklab_cartesian_white_with_alpha_matches_the_equivalent_oklch_rgb_channels() {
        // Pinned against the committed oracle's own `button-outline`
        // (dark theme) `backgroundColor` (#589) — Cartesian `a = b = 0` is
        // the same achromatic white `oklch(1 0 0)` is, just with no
        // `cos`/`sin` step needed to get there.
        let rgba = parse_oklab_to_rgba("oklab(1 0 0 / 0.045)").expect("parses");
        assert_eq!(rgba.r, 255);
        assert_eq!(rgba.g, 255);
        assert_eq!(rgba.b, 255);
        assert_eq!(rgba.a, 11); // round(0.045 * 255)
    }

    #[test]
    fn percent_alpha_is_divided_by_100() {
        let a = parse_oklch_to_rgba("oklch(1 0 0 / 15%)").expect("parses");
        let b = parse_oklch_to_rgba("oklch(1 0 0 / 0.15)").expect("parses");
        assert_eq!(a, b);
    }

    #[test]
    fn rejects_a_non_oklch_string() {
        assert_eq!(parse_oklch_to_rgba("rgba(0, 0, 0, 1)"), None);
    }
}
