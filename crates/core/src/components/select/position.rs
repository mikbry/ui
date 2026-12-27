//! Where the open list of a Select goes, as `SelectPopup` of the pinned
//! reference places it.

use mikui_style::measured::shadcn_nova::select_list;

use super::super::overlay::{aligned_to_trigger, AnchorAlign, Bounds};

/// Space between the trigger and a list that is not aligned with its item.
const GAP: f32 = 4.;
/// Least space between that list and the window; the top keeps one more.
const PADDING: f32 = 5.;
/// Space an aligned list keeps above and below in the window.
const ALIGNED_MARGIN: f32 = 10.;
/// A trigger closer to the top or bottom than this gets the plain placement.
const TRIGGER_MARGIN: f32 = 20.;
/// Least useful height of an aligned list.
const MIN_HEIGHT: f32 = 100.;
/// Scroll distances up to this count as the end.
const EDGE: f32 = 1.;

/// What a host has measured of an open list and its trigger.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ListInput {
    pub viewport: Bounds,
    pub trigger: Bounds,
    /// The value shown in the trigger.
    pub value: Option<Bounds>,
    /// The text of the chosen item, or of the first one while there is no
    /// choice. Relative to the start of the list's content.
    pub text: Option<Bounds>,
    /// The list's width and the height of all its content.
    pub width: f32,
    pub content_height: f32,
    pub rtl: bool,
    /// Lay the chosen item over the trigger when there is room. A list opened
    /// by touch passes `false`.
    pub align_item: bool,
}

/// The edge of the window an aligned list is held on, which decides how it
/// grows while it is scrolled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListHold {
    Top,
    Bottom,
    /// Neither: it does not grow.
    Free,
}

/// The side of the trigger the list opened on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListSide {
    Bottom,
    Top,
    /// Over the trigger, aligned with the item. A window resize closes it.
    Aligned(ListHold),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ListPlacement {
    pub rect: Bounds,
    pub scroll: f32,
    /// Where the opening animation scales from, relative to `rect`.
    pub origin: (f32, f32),
    pub side: ListSide,
    /// The most the list may be high.
    pub max_height: f32,
}

/// Bring the item around `text` into a panel of `height`, as
/// `scrollIntoView({block: 'nearest'})` does.
fn reveal(text: Option<Bounds>, scroll: f32, height: f32, content: f32) -> f32 {
    let Some(text) = text else { return scroll };
    let padding = select_list::item_padding(false);
    let top = text.y - padding.top;
    let bottom = text.y + text.height + padding.bottom;
    let scroll = if bottom - scroll > height {
        bottom - height
    } else if top < scroll {
        top
    } else {
        scroll
    };
    scroll.clamp(0., (content - height).max(0.))
}

/// The list below the trigger, or above it when there is more room there.
fn plain(input: &ListInput) -> ListPlacement {
    let view = input.viewport;
    let trigger = input.trigger;
    let frame = |extra: f32| Bounds {
        x: view.x + PADDING + extra,
        y: view.y + PADDING + 1. + extra,
        width: (view.width - 2. * (PADDING + extra)).max(0.),
        height: (view.height - 2. * PADDING - 1. - 2. * extra).max(0.),
    };
    let size = |height| Bounds {
        x: 0.,
        y: 0.,
        width: input.width,
        height,
    };
    // Turning to the other side asks for one more point of room than the size.
    let mut probe = size(input.content_height);
    aligned_to_trigger(
        &mut probe,
        frame(1.),
        trigger,
        false,
        AnchorAlign::Center,
        GAP,
        input.rtl,
    );
    let above = probe.y < trigger.y;

    let room = frame(0.);
    let available = if above {
        trigger.y - room.y - GAP
    } else {
        room.y + room.height - trigger.y - trigger.height - GAP
    }
    .max(0.);
    let mut rect = size(input.content_height.min(available));
    aligned_to_trigger(
        &mut rect,
        room,
        trigger,
        above,
        AnchorAlign::Center,
        GAP,
        input.rtl,
    );

    let center = trigger.x + trigger.width / 2. - rect.x;
    let origin_x = center.clamp(
        PADDING.min(rect.width / 2.),
        (rect.width - PADDING).max(rect.width / 2.),
    );
    ListPlacement {
        scroll: reveal(input.text, 0., rect.height, input.content_height),
        origin: (origin_x, if above { rect.height + GAP } else { -GAP }),
        side: if above {
            ListSide::Top
        } else {
            ListSide::Bottom
        },
        max_height: available,
        rect,
    }
}

/// Place an open list.
pub fn place_list(input: &ListInput) -> ListPlacement {
    let plain = plain(input);
    if !input.align_item {
        return plain;
    }
    let view = input.viewport;
    // In the window's own coordinates.
    let shift = |b: Bounds| Bounds {
        x: b.x - view.x,
        y: b.y - view.y,
        ..b
    };
    let trigger = shift(input.trigger);
    let value = input.value.map(shift);
    let available = plain.max_height;
    let content = input.content_height;
    let width = plain.rect.width;
    let viewport = view.height - 2. * ALIGNED_MARGIN;

    let mut left = if input.rtl {
        trigger.x + trigger.width - width
    } else {
        trigger.x
    };
    let mut offset = 0.;
    if let (Some(text), Some(value)) = (input.text, value) {
        left = if input.rtl {
            value.x + value.width - text.x - text.width
        } else {
            value.x - text.x
        };
        offset = text.y + text.height / 2. - (value.y - trigger.y + value.height / 2.);
    }
    let beneath = viewport - (trigger.y + trigger.height) + trigger.height;
    let ideal = beneath + offset + ALIGNED_MARGIN;
    let mut height = viewport.min(ideal);
    let scroll = ideal - height;
    let max_scroll = (content - height.min(available)).max(0.);
    let top_held = scroll >= max_scroll - EDGE;
    if top_held {
        height = viewport.min(plain.rect.height) - (scroll - max_scroll);
    }
    if trigger.y < TRIGGER_MARGIN
        || trigger.y + trigger.height > viewport - TRIGGER_MARGIN
        || height.ceil() + EDGE < content.min(MIN_HEIGHT)
    {
        return plain;
    }

    let (y, height, scroll, hold) = if top_held {
        let full = plain.rect.height >= viewport - 2. * ALIGNED_MARGIN;
        let top = if full { 0. } else { (viewport - ideal).max(0.) };
        let shown = height.min(available);
        let hold = if top == 0. {
            ListHold::Top
        } else {
            ListHold::Free
        };
        (ALIGNED_MARGIN + top, shown, (content - shown).max(0.), hold)
    } else {
        let shown = height.min(available);
        let y = view.height - ALIGNED_MARGIN - height;
        (
            y,
            shown,
            scroll.clamp(0., (content - shown).max(0.)),
            ListHold::Bottom,
        )
    };
    let rect = Bounds {
        x: view.x + left.clamp(PADDING, (view.width - PADDING - width).max(PADDING)),
        y: view.y + y,
        width,
        height,
    };
    // The animation scales from the item, in the box the list was measured in.
    let origin_y = input.text.map_or(0.5, |text| {
        let center = text.y + text.height / 2.;
        (center / plain.rect.height.max(1.)).clamp(0., 1.)
    });
    ListPlacement {
        rect,
        scroll: reveal(input.text, scroll, height, content),
        origin: (width / 2., origin_y * height),
        side: ListSide::Aligned(hold),
        max_height: viewport.min(available),
    }
}

/// An aligned list that was scrolled to `scroll` grows towards the other edge
/// of the window before its content moves. Returns the placement to show; once
/// it is as high as it may be, it stays.
pub fn scroll_list(input: &ListInput, current: ListPlacement, scroll: f32) -> ListPlacement {
    let content = input.content_height;
    let max_scroll = |height: f32| (content - height).max(0.);
    let height = current.rect.height;
    let max = current.max_height;
    let scroll = scroll.clamp(0., max_scroll(height));
    let mut next = ListPlacement { scroll, ..current };
    let ListSide::Aligned(hold @ (ListHold::Top | ListHold::Bottom)) = current.side else {
        return next;
    };
    if height >= max - EDGE {
        return next;
    }
    let top = hold == ListHold::Top;
    let rest = if top {
        max_scroll(height) - scroll
    } else {
        scroll
    };
    let grown = if rest <= EDGE {
        next.rect.height = height + rest.clamp(0., max - height);
        next.scroll = if top { max_scroll(height) } else { 0. };
        next.rect.height
    } else {
        let wanted = (height + rest).min(max);
        next.rect.height = wanted.ceil().min(max);
        next.scroll = if max - wanted > EDGE {
            if top {
                max_scroll(next.rect.height)
            } else {
                0.
            }
        } else if !top && scroll < max_scroll(height) {
            scroll - (rest - (height + rest - max))
        } else {
            scroll
        }
        .clamp(0., max_scroll(next.rect.height));
        next.rect.height
    };
    if !top {
        next.rect.y -= grown - height;
    }
    next
}

#[cfg(test)]
mod tests;
