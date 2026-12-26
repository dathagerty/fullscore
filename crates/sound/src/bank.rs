//! SoundFont files. SF2 holds plain samples; SF3 is the same with each compressed as Ogg Vorbis.

use std::borrow::Cow;
use std::fmt;
use std::io::Cursor;
use std::ops::Range;
use std::sync::{Arc, OnceLock};

pub const GENS: usize = 61;

/// Numbers of the generators used, from the SoundFont specification.
pub mod g {
    pub const START: usize = 0;
    pub const END: usize = 1;
    pub const LOOP_START: usize = 2;
    pub const LOOP_END: usize = 3;
    pub const START_COARSE: usize = 4;
    pub const MOD_LFO_PITCH: usize = 5;
    pub const VIB_LFO_PITCH: usize = 6;
    pub const MOD_ENV_PITCH: usize = 7;
    pub const FILTER: usize = 8;
    pub const RESONANCE: usize = 9;
    pub const MOD_LFO_FILTER: usize = 10;
    pub const MOD_ENV_FILTER: usize = 11;
    pub const END_COARSE: usize = 12;
    pub const MOD_LFO_VOLUME: usize = 13;
    pub const PAN: usize = 17;
    pub const MOD_LFO_DELAY: usize = 21;
    pub const MOD_LFO_RATE: usize = 22;
    pub const VIB_LFO_DELAY: usize = 23;
    pub const VIB_LFO_RATE: usize = 24;
    /// Delay, attack, hold, decay, sustain, release, then hold and decay by key.
    pub const MOD_ENV: usize = 25;
    pub const VOL_ENV: usize = 33;
    pub const INSTRUMENT: usize = 41;
    pub const KEYS: usize = 43;
    pub const VELOCITIES: usize = 44;
    pub const LOOP_START_COARSE: usize = 45;
    pub const FIXED_KEY: usize = 46;
    pub const FIXED_VELOCITY: usize = 47;
    pub const ATTENUATION: usize = 48;
    pub const LOOP_END_COARSE: usize = 50;
    pub const COARSE: usize = 51;
    pub const FINE: usize = 52;
    pub const SAMPLE: usize = 53;
    pub const LOOPING: usize = 54;
    pub const SCALE: usize = 56;
    /// Sounds of one class cut each other off, as a closing hi-hat does an open one.
    pub const CLASS: usize = 57;
    pub const ROOT: usize = 58;
}

/// Generators that mean something only for an instrument, not for the preset above it.
const INSTRUMENT_ONLY: [usize; 12] = [
    g::START, g::END, g::LOOP_START, g::LOOP_END, g::START_COARSE, g::END_COARSE, g::LOOP_START_COARSE,
    g::FIXED_KEY, g::FIXED_VELOCITY, g::LOOP_END_COARSE, g::LOOPING, g::ROOT,
];

/// The most a compressed sample may unpack to: about ten minutes.
const LONGEST: usize = 30_000_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BankError(&'static str);

impl fmt::Display for BankError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for BankError {}

/// Makes one setting of a sound depend on how a note is played.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Modulator {
    pub source: u16,
    pub target: u16,
    pub amount: i16,
    pub scale: u16,
    transform: u16,
}

/// Every sound gets louder with velocity unless it says otherwise.
const VELOCITY_TO_VOLUME: Modulator = Modulator { source: 0x0502, target: g::ATTENUATION as u16, amount: 960, scale: 0, transform: 0 };
/// MIDI's breath controller, which expressive sounds follow while a note is held.
pub const BREATH: u16 = 0x0080 | 2;

impl Modulator {
    fn replaces(&self, o: &Modulator) -> bool {
        (self.source, self.target, self.scale, self.transform) == (o.source, o.target, o.scale, o.transform)
    }
    pub fn is_live(&self) -> bool {
        self.source & 0xFF == BREATH || self.scale & 0xFF == BREATH
    }
    /// What it adds, given the velocity, key, and breath, each 0 to 127.
    pub fn value(&self, velocity: f32, key: f32, breath: f32) -> f32 {
        let read = |source: u16| {
            let raw = match source & 0xFF {
                0 => return 1.0,
                2 => velocity,
                3 => key,
                BREATH => breath,
                // Volume and expression are left full open; wheels and pan are centred.
                0x87 | 0x8B => 127.0,
                14 | 0x8A | 0xC7 | 0xCA => 64.0,
                _ => 0.0,
            };
            curve(source, (raw / 127.0).clamp(0.0, 1.0))
        };
        f32::from(self.amount) * read(self.source) * read(self.scale)
    }
}

/// Shapes a controller from 0..1 as its source asks: direction, polarity, and curve.
fn curve(source: u16, v: f32) -> f32 {
    let v = if source & 0x100 != 0 { 1.0 - v } else { v };
    let concave = |x: f32| (-(400.0 / 960.0) * (1.0 - x).max(1e-9).log10()).clamp(0.0, 1.0);
    let shape = |x: f32| match source >> 10 {
        0 => x,
        1 => concave(x),
        2 => 1.0 - concave(1.0 - x),
        _ => f32::from(x >= 0.5),
    };
    if source & 0x200 == 0 {
        shape(v)
    } else {
        let x = v * 2.0 - 1.0;
        if source >> 10 == 3 { if x >= 0.0 { 1.0 } else { -1.0 } } else { shape(x.abs()).copysign(x) }
    }
}

/// One sample and how to play it, for a range of keys and velocities.
#[derive(Clone, Debug)]
pub struct Region {
    pub(crate) keys: (u8, u8),
    velocities: (u8, u8),
    pub gens: [i32; GENS],
    pub modulators: Vec<Modulator>,
    pub sample: usize,
}

impl Region {
    pub fn covers(&self, key: u8, velocity: u8) -> bool {
        (self.keys.0..=self.keys.1).contains(&key) && (self.velocities.0..=self.velocities.1).contains(&velocity)
    }
}

/// A playable sound, such as "Violins Fast".
#[derive(Clone, Debug, Default)]
pub struct Patch {
    pub name: String,
    pub regions: Vec<Region>,
}

impl Patch {
    /// Whether held notes follow the level as it changes, tone and all.
    pub fn is_expressive(&self) -> bool {
        self.regions.iter().any(|r| r.modulators.iter().any(|m| m.is_live() && m.amount != 0))
    }
}

pub struct Sample {
    /// Bytes within the file.
    place: Range<usize>,
    compressed: bool,
    pub loops: Range<usize>,
    pub rate: f32,
    pub root: u8,
    pub correction: i8,
    waves: OnceLock<Arc<[i16]>>,
}

struct Preset {
    name: String,
    program: u16,
    bank: u16,
    zones: Range<usize>,
}

/// A SoundFont file, kept as it is. Samples are unpacked when asked for.
pub struct Bank {
    file: Cow<'static, [u8]>,
    presets: Vec<Preset>,
    instruments: Vec<Range<usize>>,
    preset_zones: Vec<Zone>,
    instrument_zones: Vec<Zone>,
    pub samples: Vec<Sample>,
}

#[derive(Clone, Default)]
struct Zone {
    gens: Vec<(usize, i32)>,
    modulators: Vec<Modulator>,
}

impl Zone {
    fn get(&self, gen_: usize) -> Option<i32> {
        self.gens.iter().rev().find(|x| x.0 == gen_).map(|x| x.1)
    }
    fn range(&self, gen_: usize) -> Option<(u8, u8)> {
        self.get(gen_).map(|v| ((v & 0xFF) as u8, (v >> 8 & 0xFF) as u8))
    }
}

/// Fixed-size records of one chunk.
struct Table<'a> {
    bytes: &'a [u8],
    size: usize,
}

impl<'a> Table<'a> {
    fn len(&self) -> usize {
        self.bytes.len() / self.size
    }
    fn u16(&self, row: usize, at: usize) -> u16 {
        let i = row * self.size + at;
        self.bytes.get(i..i + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]))
    }
    fn u32(&self, row: usize, at: usize) -> usize {
        usize::from(self.u16(row, at)) | usize::from(self.u16(row, at + 2)) << 16
    }
    fn byte(&self, row: usize, at: usize) -> u8 {
        self.bytes.get(row * self.size + at).copied().unwrap_or(0)
    }
    fn name(&self, row: usize) -> String {
        let b = &self.bytes[row * self.size..][..20];
        String::from_utf8_lossy(b.split(|c| *c == 0).next().unwrap_or(b)).trim().to_string()
    }
}

/// Chunks by name, looking inside lists.
fn chunks(file: &[u8], mut at: usize, end: usize, out: &mut Vec<([u8; 4], Range<usize>)>) {
    while at + 8 <= end {
        let id = [file[at], file[at + 1], file[at + 2], file[at + 3]];
        let len = u32::from_le_bytes([file[at + 4], file[at + 5], file[at + 6], file[at + 7]]) as usize;
        let body = at + 8..at.saturating_add(8).saturating_add(len).min(end);
        if &id == b"LIST" && body.len() >= 4 {
            chunks(file, body.start + 4, body.end, out);
        } else {
            out.push((id, body.clone()));
        }
        // An odd length should be followed by a zero, but MuseScore's own files leave it out.
        at = body.end + usize::from(len & 1 == 1 && file.get(body.end) == Some(&0));
    }
}

impl Bank {
    pub fn new(file: impl Into<Cow<'static, [u8]>>) -> Result<Bank, BankError> {
        let file = file.into();
        if file.len() < 12 || &file[..4] != b"RIFF" || &file[8..12] != b"sfbk" {
            return Err(BankError("This is not a SoundFont file."));
        }
        let mut found = Vec::new();
        chunks(&file, 12, file.len(), &mut found);
        let chunk = |id: &[u8; 4]| {
            found.iter().find(|c| &c.0 == id).map(|c| c.1.clone()).ok_or(BankError("This SoundFont file is incomplete."))
        };
        let table = |id, size| Ok(Table { bytes: &file[chunk(id)?], size });
        let waves = chunk(b"smpl")?;

        let zones = |bags: &Table, gens: &Table, mods: &Table| -> Vec<Zone> {
            let read = |z: usize| Zone {
                gens: (usize::from(bags.u16(z, 0))..usize::from(bags.u16(z + 1, 0)).min(gens.len()))
                    .map(|i| {
                        let (id, v) = (usize::from(gens.u16(i, 0)), gens.u16(i, 2));
                        let whole = matches!(id, g::INSTRUMENT | g::SAMPLE | g::KEYS | g::VELOCITIES);
                        (id, if whole { i32::from(v) } else { i32::from(v as i16) })
                    })
                    .filter(|x| x.0 < GENS)
                    .collect(),
                modulators: (usize::from(bags.u16(z, 2))..usize::from(bags.u16(z + 1, 2)).min(mods.len()))
                    .map(|i| Modulator {
                        source: mods.u16(i, 0),
                        target: mods.u16(i, 2),
                        amount: mods.u16(i, 4) as i16,
                        scale: mods.u16(i, 6),
                        transform: mods.u16(i, 8),
                    })
                    .collect(),
            };
            (0..bags.len().saturating_sub(1)).map(read).collect()
        };
        let preset_zones = zones(&table(b"pbag", 4)?, &table(b"pgen", 4)?, &table(b"pmod", 10)?);
        let instrument_zones = zones(&table(b"ibag", 4)?, &table(b"igen", 4)?, &table(b"imod", 10)?);
        let within = |a: u16, b: u16, len: usize| {
            let b = usize::from(b).min(len);
            usize::from(a).min(b)..b
        };

        let heads = table(b"phdr", 38)?;
        let presets = (0..heads.len().saturating_sub(1))
            .map(|i| Preset {
                name: heads.name(i),
                program: heads.u16(i, 20),
                bank: heads.u16(i, 22),
                zones: within(heads.u16(i, 24), heads.u16(i + 1, 24), preset_zones.len()),
            })
            .collect::<Vec<_>>();
        let heads = table(b"inst", 22)?;
        let instruments = (0..heads.len().saturating_sub(1))
            .map(|i| within(heads.u16(i, 20), heads.u16(i + 1, 20), instrument_zones.len()))
            .collect();
        let heads = table(b"shdr", 46)?;
        let samples = (0..heads.len().saturating_sub(1))
            .map(|i| {
                let kind = heads.u16(i, 44);
                let compressed = kind & 0x10 != 0;
                let (start, end) = (heads.u32(i, 20), heads.u32(i, 24));
                let (from, to) = (heads.u32(i, 28), heads.u32(i, 32));
                let unit = if compressed { 1 } else { 2 };
                let byte = |x: usize| waves.start.saturating_add(x.saturating_mul(unit)).min(waves.end);
                // Samples in a sound card's own memory are not in the file.
                let place = if kind & 0x8000 != 0 { 0..0 } else { byte(start)..byte(end).max(byte(start)) };
                let base = if compressed { 0 } else { start };
                Sample {
                    place,
                    compressed,
                    loops: from.saturating_sub(base)..to.saturating_sub(base),
                    rate: heads.u32(i, 36).clamp(400, 200_000) as f32,
                    root: heads.byte(i, 40).min(127),
                    correction: heads.byte(i, 41) as i8,
                    waves: OnceLock::new(),
                }
            })
            .collect::<Vec<_>>();
        if presets.is_empty() || samples.is_empty() {
            return Err(BankError("This SoundFont file has no instruments in it."));
        }
        Ok(Bank { presets, instruments, preset_zones, instrument_zones, samples, file })
    }

    /// Bank number, program and name of every sound.
    pub fn presets(&self) -> impl Iterator<Item = (u16, u16, &str)> {
        self.presets.iter().map(|p| (p.bank, p.program, &p.name[..]))
    }

    /// The first of these banks and programs that the file has.
    pub fn find(&self, wanted: &[(u16, u16)]) -> Option<Patch> {
        let preset = wanted.iter().find_map(|w| self.presets.iter().find(|p| (p.bank, p.program) == *w))?;
        Some(self.patch(preset))
    }

    fn patch(&self, preset: &Preset) -> Patch {
        let mut out = Patch { name: preset.name.clone(), regions: Vec::new() };
        let zones = &self.preset_zones[preset.zones.clone()];
        let mut common = Zone::default();
        for (i, z) in zones.iter().enumerate() {
            let Some(inst) = z.get(g::INSTRUMENT) else {
                if i == 0 {
                    common = z.clone();
                }
                continue;
            };
            let Some(inner) = self.instruments.get(inst as usize) else { continue };
            self.instrument(&self.instrument_zones[inner.clone()], &common, z, &mut out.regions);
        }
        out
    }

    fn instrument(&self, zones: &[Zone], outer_common: &Zone, outer: &Zone, out: &mut Vec<Region>) {
        let mut common = Zone::default();
        for (i, z) in zones.iter().enumerate() {
            let Some(sample) = z.get(g::SAMPLE).map(|s| s as usize) else {
                if i == 0 {
                    common = z.clone();
                }
                continue;
            };
            if sample >= self.samples.len() {
                continue;
            }
            let full = (0, 127);
            let meet = |gen_: usize| {
                let a = z.range(gen_).or(common.range(gen_)).unwrap_or(full);
                let b = outer.range(gen_).or(outer_common.range(gen_)).unwrap_or(full);
                (a.0.max(b.0), a.1.min(b.1))
            };
            let mut gens = [0; GENS];
            for i in [21, 23, 25, 26, 27, 28, 30, 33, 34, 35, 36, 38] {
                gens[i] = -12000;
            }
            gens[g::FILTER] = 13500;
            gens[g::SCALE] = 100;
            for i in [g::FIXED_KEY, g::FIXED_VELOCITY, g::ROOT] {
                gens[i] = -1;
            }
            // Within an instrument the closer setting wins; the preset then adds to it.
            for (id, v) in common.gens.iter().chain(&z.gens) {
                gens[*id] = *v;
            }
            let added = |id: usize| outer.get(id).or(outer_common.get(id)).unwrap_or(0);
            for (id, v) in gens.iter_mut().enumerate() {
                if !INSTRUMENT_ONLY.contains(&id) {
                    *v += added(id);
                }
            }
            let mut modulators = vec![VELOCITY_TO_VOLUME];
            settle(&mut modulators, &common.modulators);
            settle(&mut modulators, &z.modulators);
            let mut above = outer_common.modulators.clone();
            settle(&mut above, &outer.modulators);
            modulators.extend(above);
            modulators.retain(|m| m.amount != 0);
            out.push(Region { keys: meet(g::KEYS), velocities: meet(g::VELOCITIES), gens, modulators, sample });
        }
    }

    pub fn is_unpacked(&self, sample: usize) -> bool {
        self.samples[sample].waves.get().is_some()
    }

    /// The sample if it has been unpacked.
    pub fn waves(&self, sample: usize) -> Option<&Arc<[i16]>> {
        self.samples[sample].waves.get()
    }

    /// Unpacks a sample, which can take some milliseconds. Damaged ones come out silent.
    pub fn unpack(&self, sample: usize) {
        let s = &self.samples[sample];
        s.waves.get_or_init(|| {
            let bytes = &self.file[s.place.clone()];
            if s.compressed {
                return vorbis(bytes).unwrap_or_default().into();
            }
            bytes.as_chunks().0.iter().map(|b| i16::from_le_bytes(*b)).collect()
        });
    }
}

/// Puts new modulators in place of those for the same purpose.
fn settle(list: &mut Vec<Modulator>, new: &[Modulator]) {
    for m in new {
        list.retain(|o| !m.replaces(o));
        list.push(*m);
    }
}

fn vorbis(bytes: &[u8]) -> Option<Vec<i16>> {
    let mut reader = lewton::inside_ogg::OggStreamReader::new(Cursor::new(bytes)).ok()?;
    let mut out = Vec::new();
    while let Ok(Some(packet)) = reader.read_dec_packet() {
        out.extend_from_slice(packet.first()?);
        if out.len() > LONGEST {
            return None;
        }
    }
    Some(out)
}
