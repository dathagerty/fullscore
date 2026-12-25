# AGENTS.md

- `cargo test --workspace`, and `cargo clippy --workspace --all-targets` with no warnings.
- `score` knows nothing of drawing, `engrave` nothing of windows or input. Keep it that way.
- Pitches are stored sounding. Transpose only for display and in MusicXML.
- Every edit goes through `Document::edit` so that it can be undone and only changed measures are laid out again.
- A change to the saved form must be described in `docs/file-format.md`, and older files must still open.
- Anything the MusicXML importer cannot keep must be counted in `Import::lost`, never dropped silently.
- `web/build.sh web-dev` is the quick web build.
