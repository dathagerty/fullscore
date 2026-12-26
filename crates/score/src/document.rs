use crate::{Clef, ClefChange, Direction, Event, Header, MeasureInfo, Part, Score, StaffId, StaffMeasure, Style};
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
    InsertMeasures { at: usize, columns: Vec<Column> },
    RemoveMeasures { at: usize, count: usize },
    InsertPart { at: usize, part: Box<Part> },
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
}

impl Column {
    fn changes_clef(&self) -> bool {
        self.staves.iter().flatten().any(StaffMeasure::changes_clef)
    }
}

/// A score being edited: undo history, and a revision per measure for incremental layout.
pub struct Document {
    score: Score,
    revs: Vec<u64>,
    undo: Vec<Vec<Op>>,
    redo: Vec<Vec<Op>>,
    version: u64,
}

fn fresh() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl Document {
    /// `score` must be well formed, as from [`Score::new`] or [`from_json`](crate::from_json).
    pub fn new(score: Score) -> Self {
        let revs = score.measures.iter().map(|_| fresh()).collect();
        Document { score, revs, undo: vec![], redo: vec![], version: fresh() }
    }
    pub fn score(&self) -> &Score {
        &self.score
    }
    /// A globally unique number per measure state: equal revisions mean equal content.
    pub fn revs(&self) -> &[u64] {
        &self.revs
    }
    /// Changes whenever anything does.
    pub fn version(&self) -> u64 {
        self.version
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

    pub fn apply(&mut self, op: Op) {
        let n = self.score.measures.len();
        let inverse = match op {
            Op::Voice { staff, measure, voice, mut events } => {
                // A voice of nothing but plain rests is silence.
                if events.iter().all(|e| e.is_rest() && e.dynamic.is_none()) {
                    events.clear();
                }
                let instrument = &self.score.parts[staff.part].instrument;
                if instrument.is_kit() {
                    instrument.fit(&mut events);
                }
                let slot = &mut self.staff_measure(staff, measure).voices[voice];
                if *slot == events {
                    return;
                }
                let events = std::mem::replace(slot, events);
                self.touch(measure..measure + 1);
                Op::Voice { staff, measure, voice, events }
            }
            Op::Clefs { staff, measure, clef, clefs } => {
                let slot = self.staff_measure(staff, measure);
                if slot.clef == clef && slot.clefs == clefs {
                    return;
                }
                let clef = std::mem::replace(&mut slot.clef, clef);
                let clefs = std::mem::replace(&mut slot.clefs, clefs);
                self.touch(measure..n);
                Op::Clefs { staff, measure, clef, clefs }
            }
            Op::Directions { staff, measure, directions } => {
                let slot = &mut self.staff_measure(staff, measure).directions;
                if *slot == directions {
                    return;
                }
                let directions = std::mem::replace(slot, directions);
                self.touch(measure..measure + 1);
                Op::Directions { staff, measure, directions }
            }
            Op::Info { measure, info } => {
                if self.score.measures[measure] == info {
                    return;
                }
                let info = std::mem::replace(&mut self.score.measures[measure], info);
                self.touch(measure..measure + 1);
                Op::Info { measure, info }
            }
            Op::InsertMeasures { at, columns } => {
                let count = columns.len();
                let clefs = columns.iter().any(Column::changes_clef);
                for (i, col) in columns.into_iter().enumerate() {
                    self.score.measures.insert(at + i, col.info);
                    self.revs.insert(at + i, fresh());
                    for (part, staves) in self.score.parts.iter_mut().zip(col.staves) {
                        for (staff, m) in part.staves.iter_mut().zip(staves) {
                            staff.measures.insert(at + i, m);
                        }
                    }
                }
                // A clef change governs everything after it.
                if clefs {
                    self.touch(at..n + count);
                }
                Op::RemoveMeasures { at, count }
            }
            Op::RemoveMeasures { at, count } => {
                let columns: Vec<Column> = (0..count)
                    .map(|_| {
                        self.revs.remove(at);
                        Column {
                            info: self.score.measures.remove(at),
                            staves: self
                                .score
                                .parts
                                .iter_mut()
                                .map(|p| p.staves.iter_mut().map(|s| s.measures.remove(at)).collect())
                                .collect(),
                        }
                    })
                    .collect();
                if columns.iter().any(Column::changes_clef) {
                    self.touch(at..n);
                }
                Op::InsertMeasures { at, columns }
            }
            Op::InsertPart { at, part } => {
                self.score.parts.insert(at, *part);
                self.touch(0..n);
                Op::RemovePart { at }
            }
            Op::RemovePart { at } => {
                let part = Box::new(self.score.parts.remove(at));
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
