# AGENTS.md

- `cargo test --workspace`, and `cargo clippy --workspace --all-targets` with no warnings.
- `score` knows nothing of drawing, `engrave` nothing of windows or input. Keep it that way.
- `perform` knows nothing of how sounds are made; `sound` knows a `Performance`, not a score, and doesn't reach the
  loudspeakers. That is `crates/app/src/playback`, once for desktop and once for browsers.
- `sounds/orchestra.sf3` is made by `tools/trim-sounds.py`; change the script, not the file.
- Pitches are stored sounding. Transpose only for display and in MusicXML.
- Every edit goes through `Document::edit` so that it can be undone and only changed measures are laid out again.
- A change to the saved form must be described in `docs/file-format.md`, and older files must still open.
- Anything the MusicXML importer cannot keep must be counted in `Import::lost`, never dropped silently.
- `web/build.sh web-dev` is the quick web build.
- The first line of a commit goes in the changelog as it is, so write it for people who use the app. Unless it is something new
  for them, end the commit with `Changelog: changed`, `Changelog: fixed` or `Changelog: none`.
