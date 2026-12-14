use super::{Change::*, Field::*, Outcome::*, *};

#[derive(Default)]
struct Recorder(Vec<(Change, String, i32)>);

impl Wire for Recorder {
    fn commit(&mut self, change: Change, state: &TextEditState, x: i32) {
        self.0.push((change, state.text().into(), x));
    }
}

fn seat() -> Fence<Recorder> {
    let mut seat = Fence::new(Recorder::default());
    seat.enter(true);
    seat.focus(Some(A));
    seat
}

impl Fence<Recorder> {
    fn done(&mut self, serial: u32) -> Batch {
        self.receive(Event::Done { serial }).unwrap()
    }

    fn commit_text(&mut self, serial: u32, text: &str) -> Batch {
        self.receive(Event::CommitString {
            text: Some(text.into()),
        });
        self.done(serial)
    }

    fn preedit(&mut self, text: &str, cursor_begin: i32, cursor_end: i32) {
        self.receive(Event::PreeditString {
            text: Some(text.into()),
            cursor_begin,
            cursor_end,
        });
    }
}

#[test]
fn transfer_commits_both_edges_and_rechecks_at_delivery() {
    for via_none in [false, true] {
        let mut ui = seat();
        let queued = ui.commit_text(1, "same");
        if via_none {
            ui.focus(None);
        }
        ui.focus(Some(B));
        ui.focus(Some(B));
        let changes: Vec<_> = ui.wire.0.iter().map(|r| r.0).collect();
        assert_eq!(changes, [Enable, Disable, Enable]);
        assert_eq!(ui.apply(queued), Retired);
        for (serial, expected) in [(1, Retired), (2, Disabled), (99, Unknown), (3, Applied)] {
            let batch = ui.commit_text(serial, "same");
            assert_eq!(ui.apply(batch), expected);
        }
        assert_eq!(ui.field(A).text(), "A");
        assert_eq!(ui.field(B).text(), "Bsame");
    }
}

#[test]
fn wrap_preserves_old_session_and_disable_tombstone() {
    let mut ui = Fence::new(Recorder::default());
    ui.enter(true);
    ui.serial = u32::MAX - 2;
    ui.focus(Some(A));
    ui.move_cursor(12);
    ui.move_cursor(13);
    assert_eq!(ui.serial, 0);
    let same = ui.commit_text(u32::MAX, "!");
    assert_eq!(ui.apply(same), Applied);
    assert_eq!(ui.field(A).text(), "A!");
    ui.focus(Some(B));
    for (serial, expected) in [
        (u32::MAX, Retired),
        (0, Retired),
        (1, Disabled),
        (2, Applied),
    ] {
        let batch = ui.commit_text(serial, "b");
        assert_eq!(ui.apply(batch), expected);
    }
    assert_eq!(ui.field(B).text(), "Bb");
}

#[test]
fn evicted_serial_is_unknown_but_already_queued_batch_keeps_its_identity() {
    let mut ui = seat();
    let queued = ui.commit_text(1, "kept");
    for x in 0..HISTORY {
        ui.move_cursor(x as i32);
    }
    assert_eq!(ui.history.len(), HISTORY);
    let expired = ui.commit_text(1, "expired");
    assert_eq!(ui.apply(expired), Unknown);
    assert_eq!(ui.apply(queued), Applied);
    assert_eq!(ui.field(A).text(), "Akept");
}

#[test]
fn older_done_defers_protocol_updates_until_matching_done() {
    let mut ui = seat();
    ui.move_cursor(10);
    let batch = ui.commit_text(1, "!");
    assert_eq!(ui.apply(batch), Applied);
    ui.move_cursor(20);
    assert_eq!(ui.serial, 2);
    assert_eq!(ui.field(A).text(), "A!");
    let matching = ui.done(2);
    assert_eq!(ui.apply(matching), Applied);
    assert_eq!(ui.wire.0.last(), Some(&(Update, "A!".into(), 20)));
    let empty = ui.done(3);
    assert_eq!(ui.apply(empty), Applied);
    assert_eq!(ui.serial, 3);
}

#[test]
fn done_is_atomic_last_value_wins_and_surrounding_excludes_preedit() {
    let mut ui = seat();
    ui.preedit("old", 2, 2);
    let first = ui.done(1);
    assert_eq!(ui.apply(first), Applied);
    ui.preedit("新🙂", 7, 3);
    ui.receive(Event::CommitString {
        text: Some("replaced".into()),
    });
    ui.receive(Event::DeleteSurroundingText {
        before_length: 1,
        after_length: 0,
    });
    let second = ui.commit_text(1, "é");
    assert_eq!(ui.field(A).text(), "Aold");
    assert_eq!(ui.apply(second), Applied);
    assert_eq!(ui.field(A).text(), "é新🙂");
    assert_eq!(ui.field(A).caret(), 5);
    assert_eq!(ui.field(A).composing_selection(), Some((5, 9)));
    assert_eq!(ui.wire.0.last(), Some(&(Update, "é".into(), 0)));
    let clear = ui.done(2);
    assert_eq!(ui.apply(clear), Applied);
    assert_eq!(ui.field(A).text(), "é");
    assert!(!ui.field(A).is_composing());
}

#[test]
fn deletion_excludes_selection_and_invalid_batches_do_not_partially_edit() {
    let mut ui = seat();
    ui.fields[A as usize] = TextEditState::from_parts("éx🙂", 2, Some(3));
    ui.receive(Event::DeleteSurroundingText {
        before_length: 2,
        after_length: 4,
    });
    let batch = ui.commit_text(1, "😃");
    assert_eq!(ui.apply(batch), Applied);
    assert_eq!(ui.field(A).text(), "😃");
    ui.preedit("z", -1, -1);
    let batch = ui.done(2);
    assert_eq!(ui.apply(batch), Applied);
    let before = ui.field(A).clone();
    for length in [1, 5, u32::MAX] {
        ui.receive(Event::DeleteSurroundingText {
            before_length: length,
            after_length: 0,
        });
        let batch = ui.commit_text(2, "bad");
        assert_eq!(ui.apply(batch), Invalid);
        assert_eq!(ui.field(A), &before);
    }
    ui.preedit("é", 1, 2);
    let batch = ui.commit_text(2, "bad");
    assert_eq!(ui.apply(batch), Invalid);
    assert_eq!(ui.field(A), &before);
    assert_eq!(ui.serial, 2);
}

#[test]
fn leave_cancels_preedit_and_reenter_retires_even_the_same_field() {
    let mut ui = seat();
    ui.preedit("old", 0, 0);
    let batch = ui.done(1);
    assert_eq!(ui.apply(batch), Applied);
    let queued = ui.commit_text(1, "late");
    ui.preedit("unfinished", 0, 0);
    ui.leave();
    ui.focus(Some(B));
    assert_eq!(ui.serial, 1);
    assert_eq!(ui.field(A).text(), "A");
    ui.enter(true);
    ui.focus(Some(A));
    assert_eq!(ui.apply(queued), Retired);
    let fresh = ui.commit_text(3, "new");
    assert_eq!(ui.apply(fresh), Applied);
    assert_eq!(ui.field(A).text(), "Anew");
}

#[test]
fn identical_seat_and_field_counters_do_not_share_ownership() {
    let mut left = seat();
    let mut right = seat();
    let batch = left.commit_text(1, "wrong");
    assert_eq!(right.apply(batch), Retired);
    let batch = right.commit_text(1, "right");
    assert_eq!(right.apply(batch), Applied);
    assert_eq!(right.field(A).text(), "Aright");
    assert_eq!(left.field(A).text(), "A");
}

#[test]
fn enable_discards_partial_input_and_non_target_surfaces_cannot_enable() {
    let mut ui = seat();
    ui.leave();
    ui.enter(false);
    ui.focus(Some(A));
    assert_eq!(ui.serial, 2);
    assert_eq!(ui.wire.0.last().unwrap().0, Disable);
    ui.leave();
    ui.enter(true);
    ui.preedit("partial", 0, 0);
    ui.focus(Some(B));
    let fresh = ui.commit_text(3, "new");
    assert_eq!(ui.apply(fresh), Applied);
    assert_eq!(ui.field(B).text(), "Bnew");
}
