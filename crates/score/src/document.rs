use crate::{Articulation, Room, DirectionKind, Pages, Turn, 
    Clef, ClefChange, Direction, Event, Header, Instrument, InstrumentChange, MeasureInfo, Mix, Part, Score, StaffId,
    StaffMeasure, Style,
};
use std::sync::atomic::{AtomicU64, Ordering};

/// The primitive changes. Applying one yields the one that undoes it, so undo needs no
/// knowledge of what an edit meant.
#[derive(Clone, Debug)]
pub enum Op {
    Voice { staff: StaffId, measure: usize, voice: usize, events: Vec<Event> },
    /// The clef at the start of a measure, and those later in it.
    Clefs { staff: StaffId, measure: usize, clef: Option<Clef>, clefs: Vec<ClefChange> },
    Directions { staff: StaffId, measure: usize, directions: Vec<Direction> },
    Info { measure: usize, info: MeasureInfo },
    /// Where the first staff of a part turns to a new line or page.
    Turn { part: usize, measure: usize, turn: Option<Turn> },
    Pages { part: usize, pages: Pages },
    /// Which staff is shown as a cue.
    Cue { staff: StaffId, measure: usize, cue: Option<StaffId> },
    Fermata { staff: StaffId, measure: usize, fermata: Option<Articulation> },
    Repeats { staff: StaffId, measure: usize, repeats: Option<u8> },
    Shares { part: usize, shares: Option<u32> },
    /// The room above a staff everywhere, or on the line of a measure.
    Room { staff: StaffId, measure: Option<usize>, room: Room },
    InsertMeasures { at: usize, columns: Vec<Column> },
    RemoveMeasures { at: usize, count: usize },
    /// Cues from the parts after it are renumbered, in the others. Its own must be right already.
    InsertPart { at: usize, part: Box<Part> },
    /// There must be no cues from it.
    RemovePart { at: usize },
    Header(Header),
    Style(Style),
}

/// A whole measure, all staves included.
#[derive(Clone, Debug)]
pub struct Column {
    pub info: MeasureInfo,
    /// By part, then staff.
    pub staves: Vec<Vec<StaffMeasure>>,
    /// The parts that change instrument here.
    pub changes: Vec<(usize, Instrument)>,
}

impl Column {
    /// Whether what follows is read differently for it.
    fn governs(&self) -> bool {
        !self.changes.is_empty() || self.staves.iter().flatten().any(|m| m.changes_clef() || m.octave_lines().next().is_some())
    }
}

/// A score being edited: undo history, and a revision per measure for incremental layout.
pub struct Document {
    score: Score,
    revs: Vec<u64>,
    undo: Vec<Vec<Op>>,
    redo: Vec<Vec<Op>>,
    version: u64,
    /// Changes with how the parts are heard.
    mixed: u64,
}

fn fresh() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl Document {
    /// `score` must be well formed, as from [`Score::new`] or [`from_json`](crate::from_json).
    pub fn new(score: Score) -> Self {
        let revs = score.measures.iter().map(|_| fresh()).collect();
        Document { score, revs, undo: vec![], redo: vec![], version: fresh(), mixed: 0 }
    }
    pub fn score(&self) -> &Score {
        &self.score
    }
    /// A globally unique number per measure state: equal revisions mean equal content.
    pub fn revs(&self) -> &[u64] {
        &self.revs
    }
    /// Changes whenever the music does.
    pub fn version(&self) -> u64 {
        self.version
    }
    /// Changes whenever anything that is saved does.
    pub fn saved(&self) -> u64 {
        self.version.max(self.mixed)
    }
    /// Sets how a part is heard. This is no edit: undoing goes past it, and playing goes on.
    pub fn set_mix(&mut self, part: usize, mix: Mix) {
        if let Some(p) = self.score.parts.get_mut(part).filter(|p| p.mix != mix) {
            p.mix = mix;
            self.mixed = fresh();
        }
    }
    /// Runs an edit as part of the undo step before it, as while something is dragged.
    pub fn edit_on<R>(&mut self, f: impl FnOnce(&mut Tx) -> R) -> R {
        let steps = self.undo.len();
        let r = self.edit(f);
        if steps > 0 && self.undo.len() > steps {
            let more = self.undo.pop().unwrap_or_default();
            self.undo[steps - 1].extend(more);
        }
        r
    }
    /// Runs an edit as one undo step.
    pub fn edit<R>(&mut self, f: impl FnOnce(&mut Tx) -> R) -> R {
        let mut tx = Tx { score: &mut self.score, revs: &mut self.revs, inverse: vec![] };
        let r = f(&mut tx);
        let inverse = tx.inverse;
        if !inverse.is_empty() {
            self.undo.push(inverse);
            self.redo.clear();
            self.version = fresh();
        }
        r
    }
    /// Runs an edit that may fail, as one undo step. If it gives `None`, whatever it did is taken back.
    pub fn attempt<R>(&mut self, f: impl FnOnce(&mut Tx) -> Option<R>) -> Option<R> {
        let mut tx = Tx { score: &mut self.score, revs: &mut self.revs, inverse: vec![] };
        let r = f(&mut tx);
        let inverse = tx.inverse;
        if r.is_none() {
            let mut tx = Tx { score: &mut self.score, revs: &mut self.revs, inverse: vec![] };
            inverse.into_iter().rev().for_each(|op| tx.apply(op));
        } else if !inverse.is_empty() {
            self.undo.push(inverse);
            self.redo.clear();
            self.version = fresh();
        }
        r
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn undo(&mut self) -> bool {
        let Some(ops) = self.undo.pop() else { return false };
        let back = self.replay(ops);
        self.redo.push(back);
        true
    }
    pub fn redo(&mut self) -> bool {
        let Some(ops) = self.redo.pop() else { return false };
        let back = self.replay(ops);
        self.undo.push(back);
        true
    }
    fn replay(&mut self, ops: Vec<Op>) -> Vec<Op> {
        let mut tx = Tx { score: &mut self.score, revs: &mut self.revs, inverse: vec![] };
        for op in ops.into_iter().rev() {
            tx.apply(op);
        }
        self.version = fresh();
        tx.inverse
    }
}

/// An edit in progress. Every change goes through [`apply`](Tx::apply); the musical operations
/// are built on it.
pub struct Tx<'a> {
    pub(crate) score: &'a mut Score,
    revs: &'a mut Vec<u64>,
    inverse: Vec<Op>,
}

/// Moves marks that are at moments too fine for a file.
fn keep(marks: &mut [Direction]) {
    let mut moved = false;
    for d in marks.iter_mut() {
        let (at, len) = (d.at, d.kind.len());
        d.at = at.kept();
        if let Some(len) = d.kind.len_mut() {
            *len = len.kept_len();
        }
        moved |= (at, len) != (d.at, d.kind.len());
    }
    if moved {
        marks.sort_by_key(Direction::order);
    }
}

impl Tx<'_> {
    pub fn score(&self) -> &Score {
        self.score
    }

    fn touch(&mut self, measures: std::ops::Range<usize>) {
        for m in measures {
            if let Some(r) = self.revs.get_mut(m) {
                *r = fresh();
            }
        }
    }

    /// Whether short measures begin late depends on those before them.
    fn touch_short(&mut self, from: usize) {
        let to = (from..self.score.measures.len()).find(|m| self.score.measures[*m].actual.is_none());
        self.touch(from..to.unwrap_or(self.score.measures.len()));
    }

    /// Whether a staff for a divided part is there may depend on what is in it, and that shows in the
    /// measures around.
    fn touch_around(&mut self, id: StaffId, measure: usize) {
        if self.score.is_extra(id) {
            self.touch(measure.saturating_sub(1)..measure + 2);
        }
    }

    pub fn apply(&mut self, op: Op) {
        let n = self.score.measures.len();
        let inverse = match op {
            Op::Voice { staff, measure, voice, mut events } => {
                // A voice of nothing but plain rests is silence.
                if events.iter().all(|e| e.is_rest() && e.dynamic.is_none()) {
                    events.clear();
                }
                events.iter_mut().for_each(|e| { e.drop_loose_graces_ties(); });
                let instrument = self.score.parts[staff.part].at(measure);
                if instrument.is_kit() {
                    instrument.fit(&mut events);
                }
                let slot = &mut self.staff_measure(staff, measure).voices[voice];
                if *slot == events {
                    return;
                }
                let events = std::mem::replace(slot, events);
                self.touch(measure..measure + 1);
                self.touch_around(staff, measure);
                Op::Voice { staff, measure, voice, events }
            }
            Op::Clefs { staff, measure, clef, mut clefs } => {
                clefs.iter_mut().for_each(|c| c.at = c.at.kept());
                let slot = self.staff_measure(staff, measure);
                if slot.clef == clef && slot.clefs == clefs {
                    return;
                }
                let clef = std::mem::replace(&mut slot.clef, clef);
                let clefs = std::mem::replace(&mut slot.clefs, clefs);
                self.touch(measure..n);
                Op::Clefs { staff, measure, clef, clefs }
            }
            Op::Directions { staff, measure, mut directions } => {
                keep(&mut directions);
                let slot = &mut self.staff_measure(staff, measure).directions;
                if *slot == directions {
                    return;
                }
                let directions = std::mem::replace(slot, directions);
                let now = self.score.staff_measure(staff, measure).octave_lines();
                let same = now.eq(directions.iter().filter(|d| matches!(d.kind, DirectionKind::Octave { .. })));
                self.touch(measure..if same { measure + 1 } else { n });
                self.touch_around(staff, measure);
                Op::Directions { staff, measure, directions }
            }
            Op::Info { measure, mut info } => {
                for t in &mut info.tempos {
                    t.at = t.at.kept();
                    if let crate::Pace::Gradual(g) = &mut t.kind {
                        g.len = g.len.kept_len();
                    }
                }
                if self.score.measures[measure] == info {
                    return;
                }
                let info = std::mem::replace(&mut self.score.measures[measure], info);
                self.touch(measure..measure + 1);
                self.touch_short(measure + 1);
                Op::Info { measure, info }
            }
            Op::Room { staff, measure, room } => {
                let staves = &mut self.score.parts[staff.part].staves[staff.staff];
                let slot = match measure {
                    Some(m) => &mut staves.measures[m].room,
                    None => &mut staves.room,
                };
                Op::Room { staff, measure, room: std::mem::replace(slot, room) }
            }
            Op::Turn { part, measure, turn } => {
                let slot = &mut self.score.parts[part].staves[0].measures[measure].turn;
                if *slot == turn {
                    return;
                }
                Op::Turn { part, measure, turn: std::mem::replace(slot, turn) }
            }
            Op::Cue { staff, measure, cue } => {
                let slot = &mut self.staff_measure(staff, measure).cue;
                if *slot == cue {
                    return;
                }
                let cue = std::mem::replace(slot, cue);
                self.touch(measure..measure + 1);
                Op::Cue { staff, measure, cue }
            }
            Op::Shares { part, shares } => {
                let slot = &mut self.score.parts[part].shares;
                if *slot == shares {
                    return;
                }
                Op::Shares { part, shares: std::mem::replace(slot, shares) }
            }
            Op::Fermata { staff, measure, fermata } => {
                let slot = &mut self.staff_measure(staff, measure).fermata;
                if *slot == fermata {
                    return;
                }
                let fermata = std::mem::replace(slot, fermata);
                self.touch(measure..measure + 1);
                Op::Fermata { staff, measure, fermata }
            }
            Op::Repeats { staff, measure, repeats } => {
                let slot = &mut self.staff_measure(staff, measure).repeats;
                if *slot == repeats {
                    return;
                }
                let repeats = std::mem::replace(slot, repeats);
                self.touch(measure..measure + 1);
                Op::Repeats { staff, measure, repeats }
            }
            Op::Pages { part, pages } => {
                let slot = &mut self.score.parts[part].pages;
                if *slot == pages {
                    return;
                }
                Op::Pages { part, pages: std::mem::replace(slot, pages) }
            }
            Op::InsertMeasures { at, mut columns } => {
                columns.iter_mut().flat_map(|c| &mut c.staves).flatten().for_each(|m| keep(&mut m.directions));
                let count = columns.len();
                let governs = columns.iter().any(Column::governs);
                for p in &mut self.score.parts {
                    p.changes.iter_mut().filter(|c| c.measure >= at).for_each(|c| c.measure += count);
                }
                for (i, col) in columns.into_iter().enumerate() {
                    self.score.measures.insert(at + i, col.info);
                    self.revs.insert(at + i, fresh());
                    for (part, instrument) in col.changes {
                        let all = &mut self.score.parts[part].changes;
                        let place = all.partition_point(|c| c.measure < at + i);
                        all.insert(place, InstrumentChange { measure: at + i, instrument });
                    }
                    for (part, staves) in self.score.parts.iter_mut().zip(col.staves) {
                        for (staff, m) in part.staves.iter_mut().zip(staves) {
                            staff.measures.insert(at + i, m);
                        }
                    }
                }
                // A change of clef or instrument, or an octave line, governs everything after it.
                if governs {
                    self.touch(at..n + count);
                }
                self.touch_short(at + count);
                Op::RemoveMeasures { at, count }
            }
            Op::RemoveMeasures { at, count } => {
                let mut changes: Vec<Vec<(usize, Instrument)>> = vec![vec![]; count];
                for (part, p) in self.score.parts.iter_mut().enumerate() {
                    for c in p.changes.extract_if(.., |c| (at..at + count).contains(&c.measure)) {
                        changes[c.measure - at].push((part, c.instrument));
                    }
                    p.changes.iter_mut().filter(|c| c.measure >= at).for_each(|c| c.measure -= count);
                }
                let columns: Vec<Column> = changes
                    .into_iter()
                    .map(|changes| {
                        self.revs.remove(at);
                        Column {
                            info: self.score.measures.remove(at),
                            staves: self
                                .score
                                .parts
                                .iter_mut()
                                .map(|p| p.staves.iter_mut().map(|s| s.measures.remove(at)).collect())
                                .collect(),
                            changes,
                        }
                    })
                    .collect();
                if columns.iter().any(Column::governs) {
                    self.touch(at..n);
                }
                self.touch_short(at);
                Op::InsertMeasures { at, columns }
            }
            Op::InsertPart { at, part } => {
                self.score.parts.iter_mut().for_each(|p| p.renumber_cues(|c| if c >= at { c + 1 } else { c }));
                self.score.parts.insert(at, *part);
                self.touch(0..n);
                Op::RemovePart { at }
            }
            Op::RemovePart { at } => {
                let part = Box::new(self.score.parts.remove(at));
                self.score.parts.iter_mut().for_each(|p| p.renumber_cues(|c| if c > at { c - 1 } else { c }));
                self.touch(0..n);
                Op::InsertPart { at, part }
            }
            Op::Header(h) => {
                if self.score.header == h {
                    return;
                }
                Op::Header(std::mem::replace(&mut self.score.header, h))
            }
            Op::Style(s) => {
                if self.score.style == s {
                    return;
                }
                Op::Style(std::mem::replace(&mut self.score.style, s))
            }
        };
        self.inverse.push(inverse);
    }

    fn staff_measure(&mut self, s: StaffId, measure: usize) -> &mut StaffMeasure {
        &mut self.score.parts[s.part].staves[s.staff].measures[measure]
    }
}
