//! The rows of `Table::rows`: each is an owner like a keyed component. It is
//! built at once, from borrowed records, and lowered later with its table, so
//! its frame is put aside in between.

use std::collections::HashSet;
use std::panic::Location;

use mikui_runtime::reconcile::NodeKey;
use mikui_runtime::{AppTree, ClassParseError, NodeId};

use super::{drop_frames, lowering_depth, outside_its_run, within, Cx, PlaceId};
use crate::components::TableRow;
use crate::state::engine::access;

impl Cx {
    /// Build a row for each record, with the row's own `Cx`.
    #[track_caller]
    pub(crate) fn rows<I, K>(
        self,
        records: I,
        mut key: impl FnMut(&I::Item) -> K,
        mut row: impl FnMut(Cx, I::Item) -> TableRow,
    ) -> Vec<TableRow>
    where
        I: IntoIterator,
        K: Into<NodeKey>,
    {
        let engine = self.running();
        let site = Location::caller();
        let nth = {
            let mut run = engine.run.borrow_mut();
            let frame = run.as_mut().and_then(|run| run.frames.last_mut());
            let calls = frame.expect("running").calls.entry(site).or_default();
            *calls += 1;
            *calls - 1
        };
        let mut keys = HashSet::new();
        let mut rows = Vec::new();
        // The records and the key are application code, so no borrow is held.
        for record in records {
            let key: NodeKey = key(&record).into();
            let (id, view) = {
                let mut run = engine.run.borrow_mut();
                let run = run.as_mut().expect("running");
                if !keys.insert(key.clone()) {
                    run.fail(format!("two rows of one `Table::rows` have the key {key}"));
                    continue;
                }
                let top = run.frames.last().expect("running");
                let label = format!("row {key} in {}", top.next.label);
                let (base, start) = (top.base, top.start);
                let id = PlaceId::Row(site, nth, key.clone());
                let opened = run.open(&engine, &id, None, None, label, base, start);
                let mut frame = opened.expect("the owner of a running view is open");
                // It runs with the view above it, and so does what is in it.
                frame.next.alone = false;
                frame.row = true;
                let view = frame.view;
                run.frames.push(frame);
                (id, view)
            };
            let cx = Cx::new(self.application, view);
            let Some((at, mut built)) = within(&engine, || row(cx, record)) else {
                continue;
            };
            if let Some(run) = engine.run.borrow_mut().as_mut() {
                run.drop_above(at);
                if let Some(frame) = run.frames.pop() {
                    run.suspended.insert(view, (id, frame));
                }
            }
            drop_frames(&engine);
            built.place(cx, key);
            rows.push(built);
        }
        rows
    }

    /// Lower the cells of the row `node` as this row's owner. Only now does the
    /// owner above have the row, so one that is never lowered leaves nothing.
    /// A panic takes out this row, back to `mark`, and no other.
    pub(crate) fn lower_row(
        self,
        tree: &mut AppTree,
        node: NodeId,
        mark: (usize, u64),
        cells: impl FnOnce(&mut AppTree) -> Result<(), ClassParseError>,
    ) -> Result<(), ClassParseError> {
        let engine = access(self.application).map_err(|_| outside_its_run())?;
        {
            let mut run = engine.run.borrow_mut();
            let run = run.as_mut().ok_or_else(outside_its_run)?;
            let top = run.frames.last_mut().ok_or_else(outside_its_run)?;
            let (id, mut frame) = (run.suspended.remove(&self.view))
                .filter(|(_, frame)| frame.next.parent == Some(top.view))
                .ok_or_else(outside_its_run)?;
            top.next.places.insert(id, self.view);
            frame.base = node;
            frame.start = 0;
            frame.depth = lowering_depth();
            run.frames.push(frame);
        }
        let section = tree.get(node).and_then(|node| node.parent);
        match within(&engine, || cells(tree)) {
            Some((at, lowered)) => {
                lowered?;
                if let Some(run) = engine.run.borrow_mut().as_mut() {
                    run.leave(at, node);
                }
                drop_frames(&engine);
            }
            None => {
                if let Some(section) = section {
                    tree.discard_built(section, mark);
                }
            }
        }
        Ok(())
    }
}
