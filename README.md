# fullscore

A music notation editor for orchestral scores, on phone, tablet and desktop. Written in Rust, with its own score
model, engraving engine and renderer.

Your music stays yours: no account, no server, an [open file format](docs/file-format.md), MusicXML and MIDI in and out, and MuseScore files in.

**Status: early prototype.** You can write, edit, lay out, print and hear a score.

## What works

- Full orchestral scores with linked parts: a part is a view of the score, never a copy, so it cannot go stale.
- A condensed score to conduct from: pairs of winds and brass on one staff, with *a 2*, *1.* and *2.*, chords or two voices as reads best,
  and staves of their own on the lines where they can't share. Who shares with whom can be chosen, such as horns 1.3 and 2.4. It is made from the parts whenever it is shown, so there is nothing to keep up to date.
- Transposing instruments, stored at sounding pitch and shown as each player reads them, or all at concert pitch.
- Touch entry: press the staff, slide to the pitch under a magnifier, lift to write. A second finger cancels and pans or
  pinches instead.
- Keyboard and on-screen piano entry. Up to four voices per staff, with one rest where all of them rest alike, chords, ties, slurs and phrase marks over them, any tuplet, dynamics, articulations.
- Slurs between the staves of a piano or harp, and between voices.
- Staves, dynamics, text, tempo and rehearsal marks dragged to where you want them, in the score and in each part apart. Select a measure of a staff to move the staff: on pages that is for one line, and otherwise for all.
- Lines that go from hand to hand on piano, harp or celesta: any note can be written on the other staff and stay in its voice, with one beam between the staves. They come and go with MusicXML, and come in from MuseScore files.
- Stems, beams and the sides of slurs set by hand where the usual rules don't suit. Slurs can be pulled into shape by their ends and middle.
- Octave lines (8va, 8vb, 15ma, 15mb), which move notes on the page and never change how they sound.
- Dynamics, hairpins, words and other marks find places of their own, clear of the notes and each other. Any of them can be dragged elsewhere,
  in the score and the part apart.
- Two players on one staff can each have their own dynamics and hairpins, above it and below, and are heard that way.
- Pedal marks for piano, celesta and vibraphone, heard in playback.
- Hairpins, playing instructions and expression text over any selection, on every selected staff that plays; tremolos on one
  note or between two.
- Any time signature, in groups such as 3+2+2 that beams follow and the signature can show, or as C or cut C.
- Accidentals worked out from the key and the measure. Any note can show one as a reminder, in parentheses or not, or the
  score can add them after barlines by itself.
- Tempo marks at any note, and *rit.*, *accel.* and the like over any stretch, which playback follows. *A tempo* brings the speed back.
- Chord symbols, transposed for each player like the notes.
- Trills, with a line that follows the note through ties and over systems, short trills, mordents and turns, with
  accidentals for the notes they use. Spread chords, glissandos, bowings, fingerings, string numbers, harmonics, breaths, caesuras, short and long fermatas (over notes, rests, silent measures or barlines),
  stopped and open horn, and snap and left-hand pizzicato.
- *cresc.* and *dim.* with dashes for as long as they last, which playback follows.
- Hairpins, octave lines and pedals are made longer or shorter by pulling their ends, and snap to notes and beats.
- Artificial harmonics with one tap: a diamond a fourth above, or wherever you move it, heard as high as they sound. Any note can have a diamond, cross, triangle or slash for a head.
- Lyrics in up to twelve verses, with hyphens and lines that follow the notes. Type them straight through, or paste a whole
  verse. Dynamics move above a staff that is sung.
- Notes an instrument can't play are red on screen, and those only some players manage amber.
- Transposing a passage or the whole score by any interval, key signatures and chord symbols included, and respelling notes.
- Pickups, and measures divided by a repeat, numbered as in print. *Go to* finds a measure, rehearsal mark or tempo.
- Clef changes at any note, not only at barlines.
- Grace notes before and after a note, singly, in groups or in chords, with or without a stroke and a slur, with articulations, ornaments, fingerings and reminder accidentals of their own, and tied to each other or to the note.
- Over 80 instruments, and ready-made ensembles from string quartet to brass band and large orchestra. Add, remove, reorder and
  rename players, and save the result as an ensemble of your own to start other scores with.
- Percussion without pitch: instruments on one line, or a whole section or drum set on five, with noteheads to tell sounds
  apart. Written by touch, by letter or by name. Choose which sounds a player has, and how each is written.
- Repeats, first and second endings, segno, coda, *Fine*, and every kind of *D.C.* and *D.S.* Playback and MIDI follow them.
- Continuous score, wrapped parts for small screens, and pages as they will print, with or without the staves that rest for a whole system. A new key or time is announced at the end of the line before.
- Playback with sampled orchestral sounds, following dynamics, hairpins, articulations, slurs, tremolos, ornaments, tempo marks,
  fermatas, *pizz.* and *arco*, mutes, *sul tasto* and *sul pont.* It starts from the selection, at any speed, with a metronome and a measure counted first if wanted, for everyone or
  the part shown. Touch the score while it plays to go there, or have what is selected go around and around. Any SoundFont file can replace the sounds.
- A mixer to turn parts up or down, mute them or hear them alone, even while playing. It is saved with the score.
- Notes from a MIDI keyboard, with keys held together making a chord, and drum pads writing percussion. Browsers ask first, and
  Safari has no MIDI.
- Recording: after a measure is counted, what you play along with the metronome is written down in rhythm, triplets, ties and all, to the
  shortest note you choose. On a MIDI keyboard, or the piano on the screen. One voice at a time.
- Notes heard as they are written, moved or selected, with the instrument's own sound. This can be turned off.
- PDF export of the score or any part, or of every part at once: in a zip file, or in one PDF to print.
- What is heard saved as a WAV or FLAC file, of everyone or one part, at any speed, with a metronome to practise with if wanted.
- MusicXML import and export, including players who change instrument. How beats go together, as in 7/8 that is 3+2+2, is told from the beams. Import lists whatever it had to leave out.
- MuseScore files, of versions 3 and 4, opened as they are, without exporting them first.
- MIDI import: a part for each instrument, with voices, hands, triplets and tempo found again, also when it was played by a person and not written. How hard notes are struck becomes dynamics and hairpins, and lyrics and karaoke words go to the notes they are sung to.
- MIDI export, with the score's barlines kept and its tempo marks, fermatas and dynamics as played.
- Players who change instrument, as from flute to piccolo, with key, clef, sound and the words that tell them.
- Write a passage again in notes twice or half as long, tuplets, ties and hairpins with it.
- Signs to play the measure before again, or the two or four before, which follow whatever is written in the first and can be written out as notes.
- Divisi: give half of a section a staff of its own for some measures, shared out from its chords and voices, and put it back together later. The extra staff is only there while the section is divided, in score and part, and MusicXML keeps it.
- Cues in parts: small notes that show a resting player what another plays. They follow the score, so they cannot go stale either. In MusicXML they are hidden notes in the score, and find their way back.
- Line and page breaks where you want them, with paper and staff size, separately for the score and each part.
- Copying of notes from any beat to any other, of single marks, and of whole measures. A line can be pasted onto several staves at once.
- *Share out* for orchestrating: chords copied from a sketch go to several players, a note each, and copied lines go onto fewer staves, as chords where they move together and as two voices where they don't.
- Undo for everything. Scores are saved by themselves and stay in the app, under *My scores*.
- Earlier versions of each score, to go back to or open as a copy: every ten minutes of the last hour's work, then fewer the older they are. They are deleted with the score.

## What doesn't, yet

- A real tam-tam: a slowed cymbal stands in for it
- Groups of beats in MusicXML where neither beams nor the time signature show them
- Reading where things were moved by hand from other programs. Here staves, marks and slurs can be moved, but MusicXML leaves that out, as every program has its own usual places
- An iPhone and iPad app in the App Store: you have to build it yourself, on a Mac

## Getting it

[Releases](https://github.com/dathagerty/fullscore/releases) have the desktop app for Mac, Windows and Linux. The builds are not
signed, so Mac and Windows warn the first time; each release says how to get past that.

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

In a browser they are in its own storage, which it may clear, as Safari does after a week without a visit. Use *Save a copy…* there.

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
still there. To work on it in Xcode, open `ios/Fullscore.xcodeproj`.

## Releasing

    cargo install cargo-release git-cliff
    cargo release minor --execute

That raises the version, brings `CHANGELOG.md` up to date, commits, tags and pushes; without `--execute` it only says what it would do. `patch`, `major` or a
number such as `0.3.0` work too. GitHub then tests the tag, builds it on all three systems, checks that each build installs and
starts, and makes the release with them attached.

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
| `X` | Flip the stems of the selected notes, or put them back |
| Ctrl/Cmd Shift `↑` `↓` | Write the selected notes on the staff above or below, for a line that goes from hand to hand |
| Ctrl/Cmd `K` | Type chord symbols from the selected note on; Enter goes to the next |
| Ctrl/Cmd `L` | Type lyrics from the selected note on. A space or hyphen goes to the next note, `_` holds the word, `~` joins two on one note, `↑` `↓` change verse, Esc ends |
| `<` `>` | Crescendo, diminuendo; again to remove |
| `↑` `↓` | Move by a semitone, or to the next percussion sound; with Ctrl/Cmd, by an octave |
| `←` `→` | Move the cursor or selection |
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

`cargo test --workspace` runs the tests. `cargo run -p interchange --example convert -- in.mxl out.musicxml` (or `out.mid`) converts a file
and prints what was lost. `cargo run --release -p sound --example render -- in.mxl sounds/orchestra.sf3 out.wav` plays one into
a WAV file.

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
