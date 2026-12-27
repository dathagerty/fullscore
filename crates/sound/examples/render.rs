//! Plays a score into a WAV or FLAC file: `render <score> <soundfont> <out.wav>`. The score is a
//! `.fullscore` or MusicXML file, or `demo`.

use sound::{Bank, Encoder, Format, Player};
use std::sync::Arc;
use std::time::Instant;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [score, font, out] = &args[..] else { return Err("render <score> <soundfont> <out.wav>".into()) };
    let score = match &score[..] {
        "demo" => score::demo(),
        path if path.ends_with(".fullscore") => score::from_json(&std::fs::read_to_string(path)?)?,
        path => interchange::from_musicxml(&std::fs::read(path)?)?.score,
    };
    let rate = 48000u32;
    let what = Arc::new(perform::Performance::new(&score));
    let bank = Arc::new(Bank::new(std::fs::read(font)?)?);
    let mut player = Player::new(bank.clone(), what.clone(), rate as f32);
    let t = Instant::now();
    let needs = player.needs(0.0);
    needs.iter().for_each(|n| bank.unpack(n.sample));
    let length: usize = needs.iter().filter_map(|n| bank.waves(n.sample)).map(|w| w.len()).sum();
    println!("unpacked {} samples, {} MB, in {:.2?}", needs.len(), length >> 19, t.elapsed());
    let t = Instant::now();
    let mut frames = vec![[0.0f32; 2]; ((what.end() + 3.0) * f64::from(rate)) as usize];
    player.render(&mut frames);
    println!("rendered {:.1} s in {:.2?}", frames.len() as f64 / f64::from(rate), t.elapsed());
    let mut file = Encoder::new(if out.ends_with(".flac") { Format::Flac } else { Format::Wav }, rate);
    file.push(&frames);
    std::fs::write(out, file.finish())?;
    Ok(())
}
