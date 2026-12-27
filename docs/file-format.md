# The `.fullscore` file format

A score is one UTF-8 JSON object. Anyone may read or write it; nothing in it is hidden or encoded.

```json
{
  "format": "fullscore",
  "version": 28,
  "header": { "title": "Overture", "subtitle": "", "composer": "" },
  "measures": [
    { "time": { "beats": 4, "unit": 4 }, "key": 2, "tempo": { "text": "Maestoso", "quarters": 92 } }
  ],
  "parts": [
    {
      "instrument": {
        "id": "clarinet-bb", "name": "Clarinet in B♭", "short": "Cl.", "family": "woodwind",
        "clefs": ["treble"], "transposition": { "diatonic": -1, "chromatic": -2 }, "program": 71
      },
      "staves": [
        { "measures": [
          { "voices": [[
            { "dur": "1/2", "notes": [{ "pitch": "F#4", "tie": true }], "dynamic": "f" },
            { "dur": "1/4", "notes": [{ "pitch": "F#4" }] },
            { "dur": "1/4" }
          ], []], "directions": [{ "at": "0/1", "hairpin": { "shape": "crescendo", "len": "3/4" } }] }
        ] }
      ]
    }
  ]
}
```

Fields at their default (empty, false, none) may be left out. Readers must refuse a `version` higher than they know.

Version 2 added `directions`, `tremolo` and `alternate`. Version 3 added repeats, endings and jumps to
`measures`. Version 4 added `before` and `after` to events. Version 5 added `kit` and `lines` to
instruments, and the `percussion` clef. Version 6 added `ornament`, `arpeggio` and `gliss` to
events, and the last four `artics`. Version 7 added `clefs` to a staff's measures. Version 8 added `lyrics` to
events, and note values below `1/64`. Version 9 added `changes` to a part. Version 10 added dynamics among a
staff's `directions`, and `n`, `pppp`, `ffff`, `sfp`, `sffz`, `fz`, `rf` and `rfz`, `phrase_start` and `phrase_end`,
and `mix` to a part. Version 11 allows more than two `voices`; it leaves out empty ones at the end, where older files always
have two. Version 12 added
`chord` to `directions`. Version 13 added `tempos` and
`turn` to `measures`, `turn` to a staff's measures, `octave`
to `directions`, and `pages`. Version 14 added `pedal` to `directions`, and
`cue` to a staff's measures. Version 15 added `above` to
`directions`. Version 16 added `moved` to
`directions`, `dynamic_moved` to events, and `look` and `groups` to `time`. Version 17 added `reminder` to
notes, `leaps` to events, the last seven `artics`, and `remind` to `style`.
Version 18 added `set` to events and `way` to `leaps`. Version 19 added `slur_bend` and `phrase_bend` to `set`, `bend` to `leaps`, `moved` to `measures`,
and `room` to staves and their measures. Version 20 added `finger` and `string` to notes. Version 21 added `cross` to `set`, and
`artics` and whole notes to grace notes. Version 22 added `fermata` to measures.
Version 23 added `fermata` to a staff's measures. Version 24 added `shares` to a part. Version 25 added `head` to notes, and the head `slash`. Version 26 added `words` to hairpins. Version 27 added `divided` to a staff's measures, and staves beyond those of the instrument, and `tie` and `ornament` to grace notes. Version 28 added `repeats` to a staff's measures. Older files are valid version 28 files.

`style`, beside `header`, says how the score looks. When `hide_empty` is true, printed pages leave out instruments that rest for a
whole system, but for the first system. `pages` is the paper for the full score, and each part can have `pages` of its own, with
these optional fields: `paper`, one of `a4`, `a3`, `b4`, `letter`, `tabloid`, `nine-by-twelve` and `ten-by-thirteen` (inches);
`landscape`; and `staff`, the height of a staff in millimetres, from 2 to 12. What isn't given is up to the program.

A note can have a `head`: `x`, `circle-x`, `diamond`, `triangle` or `slash`. For strings, a `diamond` right above another note in a
chord is where the string is touched while that note is stopped, and an artificial harmonic is heard.

A note can have a `reminder`: `shown` when its accidental is written even if it isn't needed, or `bracketed` when that is in
parentheses. Accidentals that are needed are never stored. When `remind` in `style` is true, notes that were altered another way
in the measure before, or in another octave, have an accidental too.

A note can also have a `finger`, as text: `0` to `5`, or `T` for the thumb as cellists use it, and a
`string`, from 1 for the highest to 9.

An event can have `set`, for what was chosen by hand rather than left to the rules: `stem`, which is `up` or `down`; `beam`, which
is `apart` or `together` for how it goes with the note before; and `slur` and `phrase`, `up` or `down` for the side of the one that starts
there. A slur in `leaps` has its own `way` for that. `slur_bend` and `phrase_bend` there, and `bend` in `leaps`, say how far the slur was pulled from
where it would be, in the full `score` and in the `part` by itself: its `start` and `end`, each to the right and up, and its `middle` up, in
tenths of a staff space and at most 500. `cross` says how many staves below its own, or above if negative, a note is
written: from -3 to 3, and only where its part has such a staff. It still belongs to the voice it is in, so beams, slurs and
ties go on from staff to staff.

A `time` can have `groups`, the numbers of beats that go together, such as `[3, 2]`: they add up to `beats`, and there are at most
eight. Its `look` is `numbers` as a rule, `symbol` for a C in 4/4 or one with a stroke in 2/2, or `sum` to write the groups out,
as 3+2 over 8.

A measure of a part's first staff can have a `turn`, as `measures` do, for where that part is printed alone.

A measure in `measures` can have `moved`, a list of what stands above its staves and was moved by hand: `what` that is and `by` how far, as for
`moved` in `directions`. `what` is `segno`, `coda`, `rehearsal`, `tempo`, `jump`, `fine`, `to-coda`, or for one of the `tempos`
`{"pace": {"at": "1/2", "gradual": true}}`.

A staff can have `room`: how much more space there is above it than it needs, in the full `score` and in the `part` by itself, in tenths
of a staff space from -500 to 500. A measure of a staff can have `room` too, for the line of the printed page which it is on; the first
in a line that has some counts, on top of the staff's own.

A silent measure of a staff can have a `fermata` over its rest, of the same kinds as over a barline. If the staff has notes there it means nothing.

A silent measure of a staff can have `repeats`, which is 1, 2 or 4: a sign to play again the measure that is so many before, which may have such a sign itself. For 2 or 4 every measure of the group has it, and there is one sign for them all. If the staff has notes there, or that measure has another length, it means nothing.

A part whose instrument has one clef, and isn't percussion, can have up to four `staves`. Those after the first are for when the
section is divided. They are there in measures with `"divided": true`, or with anything in them, and nowhere else.

A measure of a staff can have a `cue`, such as `{"part": 1, "staff": 0}`: the staff whose notes the part shows, small, while its
own player rests. Both count from 0. It is always another part. Cues are not shown in the full score and are never played.

A part can have `shares`, a number from 0. In the condensed score two parts with the same number share a staff, if they have the
same instrument and one staff each, and a part whose number no other has gets one to itself. Those without it are paired by the app.

## Rules

- **Pitches are sounding pitches.** Written pitch is worked out from the instrument's transposition when displayed. Percussion
  with a `kit` is the exception: see below.
- Every staff has exactly one entry per entry in the top-level `measures`.
- A part has one staff per clef in its instrument.
- Each voice in a measure is either empty, meaning silent, or its durations add up to exactly the measure's length.

## `measures`

| Field | Meaning |
| --- | --- |
| `time` | `beats` over `unit`. Repeated in every measure; shown where it changes. |
| `key` | Sounding key as a count of sharps, negative for flats, from -7 to 7. |
| `actual` | Real length as a fraction of a whole note, such as `"1/4"`, when it differs from `time`, as in a pickup. |
| `tempo` | `text`, and `quarters` per minute, from the start of the measure. |
| `tempos` | What else is said about the speed, in order of `at`, the time since the start of the measure. Each has one of: `mark`, a new tempo later in the measure, with the same fields as `tempo`; `back`, words such as `"a tempo"` that bring back the last tempo marked; or `gradual`. |
| `rehearsal` | Rehearsal mark text. |
| `barline` | Right-hand barline: `single` (default), `double` or `final`. A repeat sign takes its place. |
| `fermata` | A `fermata`, `short-fermata` or `long-fermata` over that barline: everybody waits before going on. |
| `repeat_start` | A repeat goes back to the start of this measure. |
| `repeat_end` | A repeat ends with this measure. The value is how many times the music is played in all, from 2 to 32. |
| `ending` | The times through a repeat that this measure is played, such as `[1]` or `[1, 2]`, in order. Set on every measure under the bracket; neighbours with the same list share one. |
| `segno`, `coda` | The sign stands at the start of this measure. |
| `to_coda`, `fine` | The words stand at the end of this measure. |
| `turn` | What comes after this measure in the printed full score, whatever room there is: a new `line` or `page`. |
| `jump` | At the end of this measure, go back `to` the `start` or the `segno`, and play `until` the `end`, `fine` or `coda`. |

A `gradual` change of speed has its `text`, such as `"rit."`, whether it is `faster`, its `len`, which can go past the end of the
measure, and optionally `to`, the speed reached as a fraction of the one before. Without `to` it reaches the tempo marked where it
ends, or else is moderate. The speed reached stays until something else is said, which also ends it early.

A repeat with no `repeat_start` goes back to the end of the repeat before it, or to the beginning. After a jump, repeats are not
taken again and only the last ending is played. Each jump is made once. `until: coda` leaves at `to_coda` for the next `coda`.

## `parts`

`instrument.transposition` is the interval from written to sounding pitch: `diatonic` counts staff steps and `chromatic`
semitones. `program` is a General MIDI program counted from zero. `family` is one of `woodwind`, `brass`, `percussion`,
`keyboard`, `voice`, `strings`.

Where the player takes up another instrument, or goes back to one, the part has it in `changes`, a list in order such as
`[{ "measure": 12, "instrument": { … } }]`. It is played from the start of that measure, counted from zero and never the first.
It has as many clefs as the first instrument, and they apply from there until the staves have others.

`mix` is how the part is heard when the score is played: `loudness` in decibels from -30 to 12, where 0 is as usual, and `mute` and
`solo`, which are true or left out. If any part is `solo`, only those that are will be heard.

An instrument without pitch has a `kit`, a list of its sounds, at most 128. Each has:

| Field | Meaning |
| --- | --- |
| `name` | What it is, such as `"Side stick"`. |
| `at` | Where it is written, as the pitch at that place in the treble clef. Sounds that share a place differ in their `b`s and `#`s, which are not shown. No two have the same `at`. |
| `head` | Its notehead: `normal` (default), `x`, `circle-x`, `diamond` or `triangle`. |
| `key` | Its sound, as a key of General MIDI's percussion, such as 38 for a snare drum. |

A note for it has the `at` of one of these as its `pitch`. Such an instrument has only `percussion` clefs and no transposition, and
its `program` is a General MIDI kit: 0, or 48 for an orchestra's. `lines` is 5 (default) or 1 and says how many lines its staves
have. The one line is where `B4` is written.

Clefs are `treble`, `treble8vb`, `alto`, `tenor`, `bass` and `percussion`. A staff's measure may have a `clef`, which takes effect at its start
and lasts until the next. Changes inside the measure are in `clefs`, a list in time order such as
`[{ "at": "1/2", "clef": "tenor" }]`: `at` is the time since the barline, more than zero and less than the measure's length.

`voices` holds up to four lists of events, one for each voice. When there are several, the first and third have their stems up, and
the second and fourth down. An event has:

| Field | Meaning |
| --- | --- |
| `dur` | Note value as a fraction of a whole note, `2/1` to `1/256`; then a `.` per dot (at most 3); then `:3/2` for three in the time of two. For example `"1/8."` or `"1/8:3/2"`. |
| `notes` | Its pitches, lowest first. None means a rest. |
| `artics` | Any of `staccato`, `tenuto`, `accent`, `marcato`, `fermata`, `harmonic`, `up-bow`, `down-bow`, `breath`, `staccatissimo`, `stopped` (a plus), `open` (a circle), `snap`, `short-fermata`, `long-fermata`, `caesura`. A breath or caesura follows the note. |
| `dynamic` | `n` (nothing), `pppp` to `ffff`, `fp`, `sfp`, `sf`, `sfz`, `sffz`, `fz`, `rf` or `rfz`, taking effect here. |
| `leaps` | Slurs from here to a note in another voice or on another staff of the part. Each has that `staff` and `voice`, both counted from 0, and `len`, how long after this note that one starts. |
| `dynamic_moved` | How far that dynamic was moved by hand: see `moved` under `directions`. |
| `slur_start`, `slur_end` | A slur starts or ends here. |
| `phrase_start`, `phrase_end` | A second slur that lies over or across the others, such as a phrase mark, starts or ends here. |
| `tremolo` | Strokes through the stem, 1 to 5. |
| `alternate` | Pitches that `notes` alternates with, in a tremolo between two notes. `dur` is then the length of the whole tremolo, and both sides are written with that value. Needs a `tremolo`. |
| `before`, `after` | Grace notes leading to this note, and leading away from it, as at the end of a trill. Rests have none. |
| `ornament` | A sign for quick notes around the highest of `notes`: see below. Not on a rest. |
| `arpeggio` | The chord is spread: `up` from the bottom, or `down`. Not on a rest. |
| `gliss` | Slides to the next note of the voice, the highest note to the highest and so on down. Not on a rest. |
| `lyrics` | What is sung to the note: a list with a `text` for each `verse`, counted from 0 (left out) to 11, in order. `follow` is `hyphen` where the word goes on at the next syllable, `line` where its end is held under notes without a syllable. Two words on one note are joined by `‿`. Not on a rest. |

A note's `pitch` is a letter, `bb`, `b`, `#` or `##` if altered, and an octave from -1 to 10, where `C4` is middle C. `tie` joins it to
the same pitch in the next event of its voice.

An `ornament` has:

| Field | Meaning |
| --- | --- |
| `kind` | `trill`, `short-trill` (once to the note above and back), `mordent` (once to the note below), `turn`, `inverted-turn`. |
| `above`, `below` | The alteration of the *sounding* note a step above or below, -2 to 2, where the sign gives one. Without it, that note follows from the key and from accidentals earlier in the measure. Not for unpitched percussion, where a trill is a roll. |
| `line` | For a trill, a wavy line to the end of the note. A trill lasts through ties either way, up to a tied note with an ornament of its own. |

Grace notes take no time in the measure. `before` and `after` each have:

| Field | Meaning |
| --- | --- |
| `notes` | The grace notes in order, at most 64. Each has a `dur`, which says how it is written and may have dots but no tuplet, and its `pitches`, lowest first, such as `{ "dur": "1/8", "pitches": ["D5"] }`. In place of a pitch there may be a whole note, as in `notes`, such as `{ "pitch": "D5", "tie": true }`. A tie leads to the same pitch in the next grace note, or from the last one `before` to the note itself; any other means nothing. It may have `artics`, as a chord does, except for fermatas, breaths and caesuras, and an `ornament`, which is only its `kind`, such as `"trill"`. |
| `slash` | There is a stroke through the first stem. |
| `slur` | They are slurred to the note. |

One alone before a note, without a `slash`, is an appoggiatura: it is played on the beat and takes its time from the note. All others
are played quickly, just before the next beat.

`directions` are the marks that belong to a staff rather than to a note, in order of `at`, the time since the start of the measure as a
fraction of a whole note. Each has one of:

| Field | Meaning |
| --- | --- |
| `technique` | A playing instruction such as `"pizz."` or `"a2"`, written upright above the staff. |
| `chord` | A chord symbol such as `"F#m7/C#"`: the root, what is written after it, and after a stroke the bass. Like notes, it is kept as it sounds. |
| `expression` | Words such as `"dolce"`, written in italics below the staff. |
| `hairpin` | `shape` is `crescendo` or `diminuendo`; `len` is how long it lasts, as a fraction of a whole note, and may cross into later measures. With `words`, such as `"cresc."`, those are written instead of the wedge, with dashes after them. |
| `above` | Beside `dynamic`, `expression` or `hairpin`, when true: it is written over the staff and is only for the upper voices, the first and third. Others are for every voice, but where an upper one has its own. |
| `moved` | Beside any of these: how far it was moved by hand from where a program would place it. `score` and `part` are each two whole numbers, tenths of a staff space to the right and up, from -500 to 500. The first is for the full score and the second for the part by itself. |
| `octave` | An octave line: `octaves` is how many octaves higher than written its notes sound, one of 1 (8va), -1 (8vb), 2 (15ma) and -2 (15mb); `len` is how long it lasts, as for a hairpin. It covers the notes that start in that time. Their pitches are as they sound, as always. |
| `pedal` | The pedal is down for as long as `len` says, for every staff of the part. It is written on the last of them. One that starts where another ends is a change of pedal. |
