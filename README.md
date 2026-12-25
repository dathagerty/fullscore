# fullscore

A music notation editor for orchestral scores, on phone, tablet and desktop. Written in Rust, with its own score
model, engraving engine and renderer.

Your music stays yours: no account, no server, an [open file format](docs/file-format.md), and MusicXML in and out.

**Status: early prototype.** You can write, edit, lay out and print a score. There is no playback yet.

## What works

- Full orchestral scores with linked parts: a part is a view of the score, never a copy, so it cannot go stale.
- Transposing instruments, stored at sounding pitch and shown as each player reads them, or all at concert pitch.
- Touch entry: press the staff, slide to the pitch under a magnifier, lift to write. A second finger cancels and pans or
  pinches instead.
- Keyboard and on-screen piano entry. Two voices per staff, chords, ties, slurs, triplets, dynamics, articulations.
- Hairpins, playing instructions and expression text over any selection, on every selected staff that plays; tremolos on one
  note or between two.
- Continuous score, wrapped parts for small screens, and pages as they will print.
- PDF export of the score or any part, and MusicXML import and export. Import lists whatever it had to leave out.
- Undo for everything, and automatic saving of the open score.

## What doesn't, yet

- Playback and MIDI
- Lyrics, grace notes, trills and other ornaments, repeats
- Unpitched percussion, tuplets other than triplets (imported ones are shown), more than two voices
- Hiding empty staves, warning signatures at line ends, manual layout adjustment
- iPhone and iPad as a native app: use the web build there for now

## Running it

Desktop, with a current stable Rust:

    cargo run --release -p fullscore

On Linux this also needs `libxkbcommon-x11` (X11 only) and a Vulkan or OpenGL driver.

Web, into `dist/`, which any static file server can host:

    rustup target add wasm32-unknown-unknown
    cargo install wasm-bindgen-cli --version 0.2.131
    web/build.sh

## Keys

| Key | Does |
| --- | --- |
| `N` / `Esc` | Start / stop writing |
| `1`–`7` | 64th note to whole note |
| `A`–`G` | Write a note; with Shift, add it to the chord |
| `0` | Rest |
| `.` | Dot |
| `+` `-` | Sharp, flat |
| `T` / `S` | Tie, slur |
| `<` `>` | Crescendo, diminuendo; again to remove |
| `↑` `↓` | Move by a semitone; with Ctrl/Cmd, by an octave |
| `←` `→` | Move the cursor or selection |
| Ctrl/Cmd `Z`, `Shift+Z`, `C`, `V`, `A`, `S`, `O` | Undo, redo, copy, paste, select all, save, open |

## How it is put together

| Crate | Job |
| --- | --- |
| `crates/score` | The score, every edit as a reversible operation, the file format |
| `crates/engrave` | Spacing, beams, slurs, systems and pages; drawing as plain shapes; PDF |
| `crates/interchange` | MusicXML |
| `crates/app` | The editor, using `egui` for windows and controls |

Only measures that change are laid out again, so editing stays fast in long scores.

`cargo test --workspace` runs the tests. `cargo run -p interchange --example convert -- in.mxl out.musicxml` converts a file
and prints what was lost.

## License

MIT; see [LICENSE](LICENSE). The fonts have their own license, below.

## Fonts

[Bravura](https://github.com/steinbergmedia/bravura) and Old Standard, both under the SIL Open Font License; see
`assets/fonts`.
