//! Audio files: WAV, which every program reads, and FLAC, which is the same in about half the space.

/// Frames in each block of a FLAC file.
const BLOCK: usize = 4096;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    Wav,
    Flac,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Format::Wav => "wav",
            Format::Flac => "flac",
        }
    }
}

/// Puts sound in a file, a little at a time, in stereo with 16 bits.
pub struct Encoder {
    format: Format,
    rate: u32,
    out: Vec<u8>,
    /// What doesn't fill a block yet.
    waiting: Vec<[i32; 2]>,
    frames: u64,
}

impl Encoder {
    pub fn new(format: Format, rate: u32) -> Encoder {
        let mut e = Encoder { format, rate, out: Vec::new(), waiting: Vec::new(), frames: 0 };
        // Its lengths are only right once it is finished.
        e.out = e.header();
        e
    }

    fn header(&self) -> Vec<u8> {
        match self.format {
            Format::Wav => {
                let bytes = u32::try_from(self.frames * 4).unwrap_or(u32::MAX - 36);
                let mut h = b"RIFF".to_vec();
                h.extend((36 + bytes).to_le_bytes());
                h.extend(b"WAVEfmt ");
                h.extend(16u32.to_le_bytes());
                h.extend([1, 0, 2, 0]);
                h.extend(self.rate.to_le_bytes());
                h.extend((self.rate * 4).to_le_bytes());
                h.extend([4, 0, 16, 0]);
                h.extend(b"data");
                h.extend(bytes.to_le_bytes());
                h
            }
            Format::Flac => {
                let mut b = Bits(b"fLaC".to_vec(), 0);
                // The only block of facts about the file, and its length.
                b.put(0x80, 8);
                b.put(34, 24);
                b.put(BLOCK as u64, 16);
                b.put(BLOCK as u64, 16);
                // How long frames are isn't said, nor the checksum of it all.
                b.put(0, 48);
                b.put(self.rate.into(), 20);
                b.put(1, 3);
                b.put(15, 5);
                b.put(self.frames, 36);
                (0..4).for_each(|_| b.put(0, 32));
                b.0
            }
        }
    }

    /// Adds frames, left and right from -1 to 1.
    pub fn push(&mut self, frames: &[[f32; 2]]) {
        self.frames += frames.len() as u64;
        let whole = frames.iter().map(|f| f.map(|x| (x.clamp(-1.0, 1.0) * 32767.0).round() as i32));
        if self.format == Format::Wav {
            self.out.extend(whole.flatten().flat_map(|x| (x as i16).to_le_bytes()));
            return;
        }
        self.waiting.extend(whole);
        let full = self.waiting.len() / BLOCK * BLOCK;
        let first = (self.frames - self.waiting.len() as u64) / BLOCK as u64;
        for (i, block) in self.waiting[..full].chunks(BLOCK).enumerate() {
            flac_frame(block, first + i as u64, &mut self.out);
        }
        self.waiting.drain(..full);
    }

    pub fn finish(mut self) -> Vec<u8> {
        if !self.waiting.is_empty() {
            flac_frame(&self.waiting, self.frames / BLOCK as u64, &mut self.out);
        }
        let header = self.header();
        self.out[..header.len()].copy_from_slice(&header);
        self.out
    }
}

/// Bytes, and how many bits of the last are still free.
struct Bits(Vec<u8>, u32);

impl Bits {
    /// Adds the lowest bits of a number, highest first.
    fn put(&mut self, value: u64, mut count: u32) {
        while count > 0 {
            if self.1 == 0 {
                self.0.push(0);
                self.1 = 8;
            }
            let n = count.min(self.1);
            let part = (value >> (count - n)) & ((1 << n) - 1);
            *self.0.last_mut().expect("a byte was added") |= (part << (self.1 - n)) as u8;
            self.1 -= n;
            count -= n;
        }
    }
    fn signed(&mut self, value: i64, count: u32) {
        self.put(value as u64 & ((1 << count) - 1), count);
    }
}

/// One side of a block, as what is left after guessing each number from those before it.
struct Guess {
    order: usize,
    first: Vec<i64>,
    left: Vec<i64>,
    /// How finely it is divided, and the length of the plain part of each number there.
    parts: u32,
    plain: Vec<u32>,
    /// About how many bits it takes.
    cost: u64,
}

fn folded(x: i64) -> u64 {
    ((x << 1) ^ (x >> 63)) as u64
}

impl Guess {
    fn best(side: &[i64], bits: u32) -> Guess {
        let mut left = side.to_vec();
        let mut best: Option<Guess> = None;
        for order in 0..=4.min(side.len() - 1) {
            if order > 0 {
                // The difference of differences, and so on.
                left = left.windows(2).map(|w| w[1] - w[0]).collect();
            }
            let g = Guess::new(order, side, &left, bits);
            if best.as_ref().is_none_or(|b| g.cost < b.cost) {
                best = Some(g);
            }
        }
        best.expect("there is at least one order")
    }

    fn new(order: usize, side: &[i64], left: &[i64], bits: u32) -> Guess {
        let most = if side.len() == BLOCK { 6 } else { 0 };
        let divided = |parts: u32| {
            let each = side.len() >> parts;
            let pieces = (0..1usize << parts).map(|i| &left[(i * each).saturating_sub(order)..(i + 1) * each - order]);
            let plain: Vec<(u32, u64)> = pieces.map(|p| {
                let sum: u64 = p.iter().map(|x| folded(*x)).sum();
                let mean = sum / p.len().max(1) as u64;
                let about = (64 - mean.leading_zeros()).saturating_sub(1);
                let cost = |k: u32| p.iter().map(|x| (folded(*x) >> k) + 1 + u64::from(k)).sum::<u64>();
                (about.saturating_sub(1)..=about + 1).map(|k| k.min(14)).map(|k| (k, cost(k))).min_by_key(|c| c.1).expect("some were tried")
            }).collect();
            let cost = plain.iter().map(|p| p.1 + 4).sum::<u64>();
            (parts, plain.into_iter().map(|p| p.0).collect::<Vec<u32>>(), cost)
        };
        let (parts, plain, cost) = (0..=most).map(divided).min_by_key(|d| d.2).expect("one was tried");
        Guess { order, first: side[..order].to_vec(), left: left.to_vec(), parts, plain, cost: cost + order as u64 * u64::from(bits) }
    }

    fn write(&self, b: &mut Bits, bits: u32) {
        b.put(0b001_000 | self.order as u64, 7);
        b.put(0, 1);
        self.first.iter().for_each(|x| b.signed(*x, bits));
        b.put(0, 2);
        b.put(self.parts.into(), 4);
        let each = (self.left.len() + self.order) >> self.parts;
        for (i, k) in self.plain.iter().enumerate() {
            b.put(u64::from(*k), 4);
            for x in &self.left[(i * each).saturating_sub(self.order)..(i + 1) * each - self.order] {
                let x = folded(*x);
                let mut zeros = x >> k;
                while zeros > 32 {
                    b.put(0, 32);
                    zeros -= 32;
                }
                b.put(1, zeros as u32 + 1);
                b.put(x, *k);
            }
        }
    }
}

fn flac_frame(block: &[[i32; 2]], number: u64, out: &mut Vec<u8>) {
    let side = |f: fn(i64, i64) -> i64| -> Vec<i64> { block.iter().map(|x| f(x[0].into(), x[1].into())).collect() };
    let left = Guess::best(&side(|l, _| l), 16);
    let right = Guess::best(&side(|_, r| r), 16);
    let middle = Guess::best(&side(|l, r| (l + r) >> 1), 16);
    let apart = Guess::best(&side(|l, r| l - r), 17);
    // What the two sides have in common need be said only once.
    let ways = [(1, &left, 16, &right, 16), (8, &left, 16, &apart, 17), (9, &apart, 17, &right, 16), (10, &middle, 16, &apart, 17)];
    let (way, a, a_bits, b, b_bits) = ways.into_iter().min_by_key(|w| w.1.cost + w.3.cost).expect("there are four");

    let mut bits = Bits(Vec::new(), 0);
    bits.put(0b1111_1111_1111_1000, 16);
    let full = block.len() == BLOCK;
    bits.put(if full { 12 } else { 7 }, 4);
    bits.put(0, 4);
    bits.put(way, 4);
    bits.put(0b1000, 4);
    long_number(number, &mut bits);
    if !full {
        bits.put(block.len() as u64 - 1, 16);
    }
    let check = checksum(&bits.0, 0x07, 8);
    bits.put(check, 8);
    a.write(&mut bits, a_bits);
    b.write(&mut bits, b_bits);
    let check = checksum(&bits.0, 0x8005, 16);
    bits.1 = 0;
    bits.put(check, 16);
    out.extend(bits.0);
}

/// Writes a number as UTF-8 does, the smaller the shorter.
fn long_number(n: u64, b: &mut Bits) {
    if n < 0x80 {
        return b.put(n, 8);
    }
    let more = (1..6).find(|m| n < 1 << (6 * m + 6 - m)).unwrap_or(6);
    b.put(0xFF, more + 1);
    b.put(n >> (6 * more), 7 - more);
    (0..more).rev().for_each(|i| b.put(0x80 | (n >> (6 * i)) & 0x3F, 8));
}

fn checksum(bytes: &[u8], poly: u64, width: u32) -> u64 {
    let mut sum = 0u64;
    for byte in bytes {
        sum ^= u64::from(*byte) << (width - 8);
        for _ in 0..8 {
            sum <<= 1;
            if sum >> width & 1 == 1 {
                sum = (sum ^ poly) & ((1 << width) - 1);
            }
        }
    }
    sum
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Something like music, then loud noise, then silence.
    fn sound(frames: usize) -> Vec<[f32; 2]> {
        let mut seed = 1u32;
        (0..frames).map(|i| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let noise = (seed >> 16) as f32 / 32768.0 - 1.0;
            let t = i as f32 / 48000.0;
            match i * 3 / frames {
                0 => [(t * 2764.0).sin() * 0.3 + noise * 0.001, (t * 2764.0).sin() * 0.2],
                1 => [noise, if seed & 0x4000 == 0 { 1.0 } else { -1.0 }],
                _ => [0.0; 2],
            }
        }).collect()
    }

    fn encoded(format: Format, sound: &[[f32; 2]], at_once: usize) -> Vec<u8> {
        let mut e = Encoder::new(format, 48000);
        sound.chunks(at_once).for_each(|c| e.push(c));
        e.finish()
    }

    #[test]
    fn flac_is_read_back_exactly() {
        // Enough for frame numbers of more than one byte, and lengths that end anywhere in a block.
        for frames in [1, 2, 5, 4095, 4096, 4097, 150 * 4096 + 77] {
            let s = sound(frames);
            let file = encoded(Format::Flac, &s, 1000);
            let mut r = claxon::FlacReader::new(&file[..]).unwrap();
            assert_eq!((r.streaminfo().samples, r.streaminfo().sample_rate, r.streaminfo().channels), (Some(frames as u64), 48000, 2));
            let read: Vec<i32> = r.samples().map(Result::unwrap).collect();
            let wav = encoded(Format::Wav, &s, 777);
            let plain: Vec<i32> = wav[44..].chunks(2).map(|b| i16::from_le_bytes([b[0], b[1]]).into()).collect();
            assert!(read == plain, "{frames} frames");
        }
    }

    #[test]
    fn flac_takes_less_room_and_never_much_more() {
        let s = sound(90 * 4096);
        let third = s.len() / 3;
        let size = |s: &[[f32; 2]]| encoded(Format::Flac, s, 4096).len() as f64 / (s.len() * 4) as f64;
        assert!(size(&s[..third]) < 0.5);
        assert!(size(&s[third..2 * third]) < 1.15);
        assert!(size(&s[2 * third..]) < 0.1);
    }

    #[test]
    fn a_wav_file_says_how_long_it_is() {
        let file = encoded(Format::Wav, &sound(1000), 64);
        assert_eq!(file.len(), 44 + 4000);
        assert_eq!(file[4..8], 4036u32.to_le_bytes());
        assert_eq!(file[40..44], 4000u32.to_le_bytes());
    }
}
