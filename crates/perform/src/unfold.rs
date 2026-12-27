use crate::clock::Speeds;
use score::*;

/// A score written out in the order it is played, so that nothing after needs to know of repeats.
#[derive(Clone, PartialEq, Debug)]
pub struct Unfolded {
    pub score: Score,
    /// Which measure of the original each one is.
    pub order: Vec<usize>,
}

impl Unfolded {
    pub fn new(score: &Score) -> Unfolded {
        let score = &*score.written_out();
        let order = score.playing_order();
        let mut measures: Vec<MeasureInfo> = Vec::with_capacity(order.len());
        let mut first: Vec<Option<usize>> = vec![None; score.measures.len()];
        for (i, &m) in order.iter().enumerate() {
            let mut info = score.measures[m].without_signs();
            // Going back, the speed is what it was there the first time.
            if let Some(j) = first[m].filter(|_| m <= order[i - 1] && info.tempo.is_none()) {
                let (then, now) = (Speeds::new(&measures[..j]), Speeds::new(&measures));
                if (then.now, then.marked) != (now.now, now.marked) {
                    info.tempo = Some(Tempo { text: String::new(), quarters: then.now as f32 });
                    // It stands for what brought the speed back, too.
                    info.tempos.retain(|t| !(t.at.is_zero() && t.kind.slot() == 0));
                }
            }
            first[m].get_or_insert(i);
            measures.push(info);
        }
        let staff = |s: &Staff| Staff { room: s.room, measures: order.iter().map(|m| s.measures[*m].clone()).collect() };
        let part = |p: &Part| {
            let changed = |i: &usize| *i > 0 && p.at(order[*i]) != p.at(order[*i - 1]);
            let change = |i| InstrumentChange { measure: i, instrument: p.at(order[i]).clone() };
            // It can come to a later instrument first only by a mark that skips, but it is allowed.
            let first = order.first().map_or(&p.instrument, |m| p.at(*m));
            Part {
                instrument: first.clone(),
                changes: (0..order.len()).filter(changed).map(change).collect(),
                mix: p.mix,
                pages: p.pages, shares: None,
                staves: p.staves.iter().map(staff).collect(),
            }
        };
        let parts = score.parts.iter().map(part).collect();
        Unfolded { score: Score { header: score.header.clone(), style: score.style, measures, parts }, order }
    }

    /// Where the measure played `i`th was played first, if a repeat or jump has just gone back to it.
    pub(crate) fn back_to(&self, i: usize) -> Option<usize> {
        let m = self.order[i];
        (i > 0 && m <= self.order[i - 1]).then(|| self.order[..i].iter().position(|x| *x == m)).flatten()
    }
}
