# fullscore

A music notation editor for orchestral scores, on phone, tablet and desktop. Written in Rust, with its own score
model, engraving engine and renderer.

Your music stays yours: no account, no server, and an [open file format](docs/file-format.md). MusicXML and MIDI go in and
out, and MuseScore files open as they are.

**Status: early.** Most of what an orchestral score needs is there, and importing has been tried on hundreds of real scores, but
few people have written music with it yet. Keep a copy of anything that matters. [What is new](CHANGELOG.md).

## What works

### Scores and parts

- Linked parts: a part is a view of the score, never a copy, so it cannot go stale.
- A condensed score to conduct from: pairs of winds and brass on one staff, with *a 2*, *1.* and *2.*, as chords or two voices,
  and on staves of their own on the lines where they can't share. You can choose who shares, such as horns 1.3 and 2.4.
- Transposing instruments, stored at sounding pitch and shown as each player reads them, or all at concert pitch.
- Over 80 instruments, and ready-made ensembles from string quartet to brass band and large orchestra. Add, remove, reorder and
  rename players, and keep the result as an ensemble of your own.
- Players who change instrument, as from flute to piccolo, with key, clef, sound and the words that tell them.
- Divisi: part of a section gets a staff of its own for some measures, shared out from its chords and voices, and can be put back
  together later.
- *Share out* for orchestrating: chords from a sketch go to several players, a note each. Copied lines can also be gathered on
  fewer staves, as chords where they move together and as two voices where they don't.
- Cues in parts, which follow what the other player plays.
- Percussion without pitch: instruments on one line, or a whole section or drum set on five. Choose which sounds a player has,
  and how each is written.

### Writing and editing

- Touch: press the staff, slide to the pitch under a magnifier, lift to write. A second finger cancels, and pans or pinches
  instead.
- Letters on a keyboard, a piano on the screen, or a MIDI keyboard or drum pads. Browsers ask before they allow MIDI, and Safari
  has none.
- Recording: play along with the metronome, and it is written down in rhythm, to the shortest note you choose. One voice at a
  time.
- Notes are heard as they are written, moved or selected. This can be turned off.
- Copying from any beat to any other, of notes, single marks or whole measures, and onto several staves at once.
- Transposing a passage or the whole score, with its key signatures and chord symbols, and respelling notes.
- Writing a passage again in notes twice or half as long.
- Notes an instrument can't play are red on screen, and those only some players manage are amber.
- *Go to* finds a measure, rehearsal mark or tempo.
- Undo for everything. Scores are saved by themselves and stay in the app, under *My scores*, with earlier versions to go back to
  or open as a copy.

### Notation

- Up to four voices on a staff, chords, ties, any tuplet, and grace notes before or after a note, with marks of their own.
- Any time signature, in groups such as 3+2+2 that beams follow, or as C or cut C. Pickups are numbered as in print.
- Clef changes at any note. A new key or time is announced at the end of the line before.
- Accidentals worked out from the key and the measure, with reminders where you want them or after barlines by themselves.
- Slurs, and phrase marks over them, also from staff to staff and voice to voice.
- Lines that cross between the staves of a piano, harp or celesta, with one beam between them.
- Dynamics, hairpins, and *cresc.* and *dim.* with dashes, for a whole staff or for each of two voices on it.
- Tempo marks at any note, and *rit.*, *accel.* and the like over any stretch.
- Articulations, bowings, fingerings, string numbers, harmonics, breaths, caesuras, stopped and open horn, snap and left-hand
  pizzicato, and fermatas over notes, rests or barlines.
- Trills, mordents and turns with their accidentals, tremolos on one note or between two, spread chords and glissandos.
- Diamonds, crosses, triangles and slashes for noteheads, and artificial harmonics with one tap.
- Octave lines, pedal marks, chord symbols, playing instructions and expression text.
- Lyrics in up to twelve verses. Type them straight through, or paste a whole verse.
- Repeats, endings, segno, coda, *Fine*, and every kind of *D.C.* and *D.S.* Signs to play the measure before again, or the two or
  four before.

### On the page

- One continuous line, lines wrapped to a small screen, or pages as they will print, with or without the staves that rest for a
  whole system.
- Marks find places of their own, clear of the notes and each other. Where that doesn't suit, drag them, and staves too, in the
  score and in each part apart.
- Slurs are pulled into shape by their ends and middle, and hairpins, octave lines and pedals made longer or shorter by their
  ends. Stems, beams and the sides of slurs can be set by hand.
- Line and page breaks, paper and staff size, separately for the score and each part.

### Playback

- Sampled orchestral sounds that follow the marks: dynamics and hairpins, articulations, slurs, ornaments, tempo, fermatas,
  repeats, pedals, *pizz.* and *arco*, mutes, *sul tasto* and *sul pont.* Any SoundFont file can replace them.
- From the selection, at any speed, for everyone or the part shown, with a metronome and a measure counted first if wanted. Touch
  the score to jump there, or have a passage go around and around.
- A mixer to turn parts up or down, mute them or hear them alone. It is saved with the score.

### In and out

| | In | Out |
| --- | --- | --- |
| MusicXML | Yes, with a list of whatever had to be left out | Yes |
| MIDI | Yes: voices, hands, triplets, tempo, dynamics and lyrics are found again, also when a person played it | Yes, as it is heard |
| MuseScore 3 and 4 | Yes, with the same list | Through MusicXML |
| PDF | | The score, any part, or every part at once |
| WAV, FLAC | | Everyone or one part, at any speed |

## What doesn't, yet

- Microtones, figured bass, guitar tablature and chord diagrams
- *Col legno* and a real tam-tam in playback: the first sounds as usual, and a slowed cymbal stands in for the second
- Reading from MusicXML where things were moved by hand, as every program has its own usual places
- An iPhone and iPad app in the App Store: you have to build it yourself, on a Mac
- A website to try it on: you have to build and host that yourself too

## Getting it

[Releases](https://github.com/dathagerty/fullscore/releases) have the desktop app for Mac, Windows and Linux. The builds are not
signed, so Mac and Windows warn the first time; each release says how to get past that. If none is there yet, or for an iPad or
iPhone, [build it](#building-it).

## Opening files

*Open a file…* in the ☰ menu takes Fullscore's own files, MusicXML, MuseScore and MIDI files. They also open when you
double-click them on a computer or touch them in the Files app, or through *Share* or *Open with* where another app comes
first. Whatever comes from elsewhere is copied to *My scores*, and the file itself stays as it is.

## Where scores are

Each is one file in the [open format](docs/file-format.md), yours to copy, back up or put under version control:

| | |
|---|---|
| iPad and iPhone | the Files app, under *On My iPad* (or *iPhone*), *Fullscore* |
| Mac | `~/Library/Application Support/fullscore/scores` |
| Windows | `%APPDATA%\fullscore\data\scores` |
| Linux | `~/.local/share/fullscore/scores` |

In a browser they are in its own storage, which it may clear, as Safari does after a week without a visit. Use *Save a copy…*
there.

## Building it

Desktop, with a current stable Rust:

    cargo run --release -p fullscore

On Linux this also needs ALSA's development files (`libasound2-dev` or `alsa-lib-devel`) to build, and
`libxkbcommon-x11` (X11 only) and a Vulkan or OpenGL driver to run.

Web, into `dist/`, which any static file server can host:

    rustup target add wasm32-unknown-unknown
    cargo install wasm-bindgen-cli --version 0.2.131
    web/build.sh

iPad and iPhone, on a Mac with Xcode signed in to an Apple ID, and the device connected with Developer Mode on:

    tools/ipad.sh

It builds, signs, installs and starts the app. With a free Apple ID that lasts seven days; run it again and your score is
still there. Update every device before moving scores between them, as older versions refuse files from newer ones. To work on
it in Xcode, open `ios/Fullscore.xcodeproj`.

## Releasing

    cargo install cargo-release git-cliff
    cargo release minor --execute

That raises the version, brings `CHANGELOG.md` up to date, commits, tags and pushes; without `--execute` it only says what it
would do. `patch`, `major` or a number such as `0.3.0` work too. GitHub then tests the tag, builds it on all three systems, checks
that each build installs and starts, and makes the release with them attached.

[git-cliff](https://git-cliff.org) writes the changelog, and what is new in each release, from the first lines of the commits.
A commit counts as something new unless a line at its end says `Changelog: changed`, `Changelog: fixed`, or `Changelog: none` for
what nobody who uses the app would notice. `git cliff --unreleased` shows what the next release would say.

`tools/package.sh` makes the installer for the system it runs on, with `cargo install cargo-packager --version 0.11.8`.

## Keys

| Key | Does |
| --- | --- |
| Space | Play, pause |
| Shift Space | Record what is played on a keyboard, and stop. Esc throws it away |
| `N` / `Esc` | Start / stop writing |
| `1`–`7` | 64th note to whole note |
| `A`–`G` | Write a note; with Shift, add it to the chord. For percussion, the sound at that place in the treble clef |
| `0` | Rest |
| `.` | Dot |
| Ctrl/Cmd `2`–`9` | Tuplet of that many; again to stop. Browsers may keep these keys for themselves |
| `/` | Add a grace note to the selected note; while writing, make the notes that follow grace notes of the last one |
| `+` `-` | Sharp, flat |
| `T` / `S` | Tie, slur |
| Enter | Change what the selected tempo, rehearsal mark, chord symbol or text says; the same as tapping it twice |
| `R` | Write what is selected again, right after it |
| Alt `0`–`6` | Finger for the selected note, 6 being the thumb of a cellist, and on to the next |
| `J` | Give the selected notes their other name, as A♭ for G♯ |
| `X` | Flip the stems of the selected notes, or put them back |
| Ctrl/Cmd Shift `↑` `↓` | Write the selected notes on the staff above or below, for a line that goes from hand to hand |
| Ctrl/Cmd `K` | Type chord symbols from the selected note on; Enter goes to the next |
| Ctrl/Cmd `L` | Type lyrics from the selected note on. A space or hyphen goes to the next note, `_` holds the word, `~` joins two on one note, `↑` `↓` change verse, Esc ends |
| `<` `>` | Crescendo, diminuendo; again to remove |
| `↑` `↓` | Move by a semitone, or to the next percussion sound; with Ctrl/Cmd, by an octave |
| `←` `→` | Move the cursor or selection |
| Alt `↑` `↓` | Go to the staff above or below |
| Delete, Backspace | Delete what is selected; while writing, Backspace goes back a note and removes it |
| Ctrl/Cmd `G` | Go to a measure, rehearsal mark or tempo |
| Ctrl/Cmd `Z`, `Shift+Z`, `X`, `C`, `V`, `A`, `S`, `O` | Undo, redo, cut, copy, paste, select all, save, open |

## How it is put together

| Crate | Job |
| --- | --- |
| `crates/score` | The score, every edit as a reversible operation, the file format |
| `crates/engrave` | Spacing, beams, slurs, systems and pages; drawing as plain shapes; PDF |
| `crates/interchange` | MusicXML, MIDI, reading MuseScore files |
| `crates/perform` | Turns a score into notes in seconds, with their loudness and manner of playing |
| `crates/sound` | Plays those from SoundFont files: sampler, seating, room |
| `crates/app` | The editor, using `egui` for windows and controls |

Only measures that change are laid out again, so editing stays fast in long scores.

`cargo test --workspace` runs the tests. `cargo run -p interchange --example convert -- in.mxl out.musicxml` (or `out.mid`)
converts a MusicXML, MuseScore or MIDI file and prints what was lost. `cargo run --release -p sound --example render -- in.mxl
sounds/orchestra.sf3 out.wav` plays one into a WAV file.

## License

MIT; see [LICENSE](LICENSE). The fonts and sounds have their own licenses, below.

## Fonts

[Bravura](https://github.com/steinbergmedia/bravura) and Old Standard, both under the SIL Open Font License; see
`assets/fonts`.

## Sounds

`sounds/orchestra.sf3` is a small selection from [MuseScore_General](https://musescore.org/en/handbook/3/soundfonts-and-sfz-files)
by S. Christian Collins, made by `tools/trim-sounds.py`. It builds on Frank Wen's Fluid R3 and on strings from Versilian
Studios' Chamber Orchestra. MIT, with parts in the public domain; see [sounds/LICENSE](sounds/LICENSE). The full font also
works, and sounds better still.
