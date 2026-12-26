//! Sets of instruments to start a score with.

use crate::{Instrument, catalog, Key, Score, TimeSig, from_json, instrument, to_json};
use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Ensemble {
    pub name: String,
    pub instruments: Vec<Instrument>,
}

/// Groups of ensembles, their players by catalog id. `*2` is so many of them, each with a part;
/// `=1,3` is one part for those players.
const ENSEMBLES: &[(&str, &[(&str, &str)])] = &[
    ("Orchestras", &[
        ("Symphony orchestra", "piccolo flute*2 oboe*2 clarinet-bb*2 bassoon*2 horn-f=1,3 horn-f=2,4 trumpet-bb*2 trombone=1,2 \
          bass-trombone tuba timpani percussion harp violin*2 viola cello double-bass"),
        ("Large orchestra", "piccolo flute*2 oboe*2 english-horn clarinet-bb*2 bass-clarinet bassoon*2 contrabassoon horn-f=1,3 \
          horn-f=2,4 trumpet-c*3 trombone*2 bass-trombone tuba timpani percussion*2 harp celesta violin*2 viola cello double-bass"),
        ("Classical orchestra", "flute*2 oboe*2 clarinet-bb*2 bassoon*2 horn-f*2 trumpet-c*2 timpani violin*2 viola cello double-bass"),
        ("String orchestra", "violin*2 viola cello double-bass"),
        ("Orchestra and choir", "flute*2 oboe*2 clarinet-bb*2 bassoon*2 horn-f*2 trumpet-c*2 trombone*2 bass-trombone timpani organ \
          soprano alto tenor bass violin*2 viola cello double-bass"),
        ("Theatre orchestra", "flute clarinet-bb alto-sax horn-f trumpet-bb*2 trombone percussion drum-set piano violin*2 cello double-bass"),
    ]),
    ("Bands", &[
        ("Concert band", "piccolo flute*2 oboe clarinet-bb*3 bass-clarinet bassoon alto-sax*2 tenor-sax baritone-sax horn-f*2 \
          trumpet-bb*3 trombone*2 bass-trombone euphonium tuba timpani percussion*2"),
        ("Brass band", "cornet-eb cornet*3 flugelhorn tenor-horn*3 baritone-horn*2 trombone-tc*2 bass-trombone euphonium-tc \
          bass-eb bass-bb timpani percussion"),
        ("Big band", "alto-sax*2 tenor-sax*2 baritone-sax trumpet-bb*4 trombone*3 bass-trombone drum-set piano jazz-guitar jazz-bass"),
        ("Jazz combo", "alto-sax tenor-sax trumpet-bb drum-set piano jazz-guitar jazz-bass"),
        ("Rock band", "drum-set electric-piano electric-guitar*2 bass-guitar voice"),
    ]),
    ("Chamber music", &[
        ("String quartet", "violin*2 viola cello"),
        ("String trio", "violin viola cello"),
        ("String quintet", "violin*2 viola*2 cello"),
        ("Piano trio", "violin cello piano"),
        ("Piano quartet", "violin viola cello piano"),
        ("Piano quintet", "violin*2 viola cello piano"),
        ("Wind quintet", "flute oboe clarinet-bb horn-f bassoon"),
        ("Brass quintet", "trumpet-bb*2 horn-f trombone tuba"),
        ("Clarinet quartet", "clarinet-bb*3 bass-clarinet"),
        ("Saxophone quartet", "soprano-sax alto-sax tenor-sax baritone-sax"),
        ("Recorder quartet", "soprano-recorder alto-recorder tenor-recorder bass-recorder"),
    ]),
    ("Voices", &[
        ("Mixed choir", "soprano alto tenor bass"),
        ("Mixed choir and piano", "soprano alto tenor bass piano"),
        ("Mixed choir and organ", "soprano alto tenor bass organ"),
        ("Upper voices", "soprano*2 alto*2"),
        ("Lower voices", "tenor*2 bass*2"),
        ("Voice and piano", "voice piano"),
    ]),
    ("Solo", &[("Piano", "piano"), ("Organ", "organ"), ("Guitar", "guitar")]),
];

/// The ensembles that come with the app, in groups.
pub fn ensembles() -> impl Iterator<Item = (&'static str, Vec<Ensemble>)> {
    ENSEMBLES.iter().map(|(group, list)| {
        (*group, list.iter().map(|(name, players)| Ensemble { name: (*name).into(), instruments: gather(players) }).collect())
    })
}

/// The instruments of a standard symphony orchestra, numbered where a section is split.
pub fn orchestra() -> Vec<Instrument> {
    gather(ENSEMBLES[0].1[0].1)
}

fn gather(players: &str) -> Vec<Instrument> {
    let mut out = Vec::new();
    for player in players.split_whitespace() {
        let (id, count) = player.split_once('*').map_or((player, 1), |(id, n)| (id, n.parse().unwrap_or(1)));
        let (id, desk) = id.split_once('=').map_or((id, None), |(id, d)| (id, Some(d.replace(',', ", "))));
        let Some(mut i) = instrument(id) else { continue };
        if let Some(d) = desk {
            (i.name, i.short) = (format!("{} {d}", i.name), format!("{} {d}", i.short));
        }
        out.extend(std::iter::repeat_n(i, count));
    }
    number(out.iter_mut());
    out
}

/// Numbers instruments that there are several of, and takes the number off one that is left alone.
/// Those with a name of their own keep it.
pub fn number<'a>(all: impl Iterator<Item = &'a mut Instrument>) {
    let mut groups: Vec<(Instrument, Vec<&mut Instrument>)> = Vec::new();
    for i in all {
        let Some(plain) = instrument(&i.id) else { continue };
        let numeral = |n: &str| n.parse::<u8>().is_ok() || !n.is_empty() && n.chars().all(|c| "IVX".contains(c));
        if i.name != plain.name && !i.name.strip_prefix(&plain.name).and_then(|n| n.strip_prefix(' ')).is_some_and(numeral) {
            continue;
        }
        match groups.iter_mut().find(|g| g.0.id == plain.id) {
            Some(g) => g.1.push(i),
            None => groups.push((plain, vec![i])),
        }
    }
    for (plain, mut group) in groups {
        let alone = group.len() == 1;
        for (n, i) in group.iter_mut().enumerate() {
            let roman = ["I", "II", "III", "IV"].get(n).filter(|_| plain.id == "violin");
            let nth = roman.map_or_else(|| (n + 1).to_string(), |r| r.to_string());
            let with = |s: &str| if alone { s.to_string() } else { format!("{s} {nth}") };
            // One that is right already may have been given another short name.
            if i.name != with(&plain.name) {
                (i.name, i.short) = (with(&plain.name), with(&plain.short));
            }
        }
    }
}

/// Where a new instrument goes: after the last one of its family that comes no later in score order.
pub fn place<'a>(all: impl Iterator<Item = &'a Instrument>, new: &Instrument) -> usize {
    let rank = |i: &Instrument| catalog().position(|c| c.id == i.id);
    let all: Vec<&Instrument> = all.collect();
    let family = || all.iter().enumerate().filter(|(_, i)| i.family == new.family);
    let before = family().rfind(|(_, i)| rank(i).is_some_and(|r| Some(r) <= rank(new)));
    match (before, family().next()) {
        (Some((at, _)), _) => at + 1,
        (None, Some((at, _))) => at,
        (None, None) => all.iter().filter(|i| i.family < new.family).count(),
    }
}

pub fn ensembles_to_json(all: &[Ensemble]) -> String {
    serde_json::to_string(all).expect("ensembles are plain data")
}

/// Reads ensembles back, leaving out any that no score could have.
pub fn ensembles_from_json(text: &str) -> Vec<Ensemble> {
    let mut all: Vec<Ensemble> = serde_json::from_str(text).unwrap_or_default();
    all.retain(|e| {
        let score = Score::new("", e.instruments.clone(), 1, TimeSig::new(4, 4), Key::new(0));
        !e.instruments.is_empty() && from_json(&to_json(&score)).is_ok()
    });
    all
}
