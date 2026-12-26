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
        let order = score.playing_order();
        let mut tempo = None;
        let mut entering: Vec<Option<&Tempo>> = vec![None; score.measures.len()];
        let mut seen = vec![false; score.measures.len()];
        let measures = order.iter().enumerate().map(|(i, &m)| {
            let mut info = score.measures[m].without_signs();
            // Going back, the speed is what it was there the first time.
            if i > 0 && m <= order[i - 1] && seen[m] && info.tempo.is_none() && tempo != entering[m] {
                tempo = entering[m];
                let quarters = tempo.map_or(crate::clock::USUAL, |t: &Tempo| t.quarters);
                info.tempo = Some(Tempo { text: String::new(), quarters });
            }
            if !seen[m] {
                (seen[m], entering[m]) = (true, tempo);
            }
            tempo = score.measures[m].tempo.as_ref().or(tempo);
            info
        });
        let measures = measures.collect();
        let staff = |s: &Staff| Staff { measures: order.iter().map(|m| s.measures[*m].clone()).collect() };
        let part = |p: &Part| {
            let changed = |i: &usize| *i > 0 && p.at(order[*i]) != p.at(order[*i - 1]);
            let change = |i| InstrumentChange { measure: i, instrument: p.at(order[i]).clone() };
            // It can come to a later instrument first only by a mark that skips, but it is allowed.
            let first = order.first().map_or(&p.instrument, |m| p.at(*m));
            Part {
                instrument: first.clone(),
                changes: (0..order.len()).filter(changed).map(change).collect(),
                mix: p.mix,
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
