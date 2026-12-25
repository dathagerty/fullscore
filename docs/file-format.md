# The `.fullscore` file format

A score is one UTF-8 JSON object. Anyone may read or write it; nothing in it is hidden or encoded.

```json
{
  "format": "fullscore",
  "version": 2,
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

Version 2 added `directions`, `tremolo` and `alternate`. A version 1 file is a valid version 2 file without them.

## Rules

- **Pitches are sounding pitches.** Written pitch is worked out from the instrument's transposition when displayed.
- Every staff has exactly one entry per entry in the top-level `measures`.
- A part has one staff per clef in its instrument.
- Each voice in a measure is either empty, meaning silent, or its durations add up to exactly the measure's length.

## `measures`

| Field | Meaning |
| --- | --- |
| `time` | `beats` over `unit`. Repeated in every measure; shown where it changes. |
| `key` | Sounding key as a count of sharps, negative for flats, from -7 to 7. |
| `actual` | Real length as a fraction of a whole note, such as `"1/4"`, when it differs from `time`, as in a pickup. |
| `tempo` | `text`, and `quarters` per minute. |
| `rehearsal` | Rehearsal mark text. |
| `barline` | Right-hand barline: `single` (default), `double` or `final`. |

## `parts`

`instrument.transposition` is the interval from written to sounding pitch: `diatonic` counts staff steps and `chromatic`
semitones. `program` is a General MIDI program counted from zero. `family` is one of `woodwind`, `brass`, `percussion`,
`keyboard`, `voice`, `strings`.

Clefs are `treble`, `treble8vb`, `alto`, `tenor` and `bass`. A staff's measure may have a `clef`, which takes effect at its start
and lasts until the next.

`voices` holds two lists of events. An event has:

| Field | Meaning |
| --- | --- |
| `dur` | Note value as a fraction of a whole note, `2/1` to `1/64`; then a `.` per dot (at most 3); then `:3/2` for three in the time of two. For example `"1/8."` or `"1/8:3/2"`. |
| `notes` | Its pitches, lowest first. None means a rest. |
| `artics` | Any of `staccato`, `tenuto`, `accent`, `marcato`, `fermata`. |
| `dynamic` | `ppp` to `fff`, `fp`, `sf` or `sfz`, taking effect here. |
| `slur_start`, `slur_end` | A slur starts or ends here. |
| `tremolo` | Strokes through the stem, 1 to 5. |
| `alternate` | Pitches that `notes` alternates with, in a tremolo between two notes. `dur` is then the length of the whole tremolo, and both sides are written with that value. Needs a `tremolo`. |

A note's `pitch` is a letter, `bb`, `b`, `#` or `##` if altered, and an octave from -1 to 10, where `C4` is middle C. `tie` joins it to
the same pitch in the next event of its voice.

`directions` are the marks that belong to a staff rather than to a note, in order of `at`, the time since the start of the measure as a
fraction of a whole note. Each has one of:

| Field | Meaning |
| --- | --- |
| `technique` | A playing instruction such as `"pizz."` or `"a2"`, written upright above the staff. |
| `expression` | Words such as `"dolce"`, written in italics below the staff. |
| `hairpin` | `shape` is `crescendo` or `diminuendo`; `len` is how long it lasts, as a fraction of a whole note, and may cross into later measures. |
