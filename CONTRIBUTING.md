# Contributing to Rex Preview

## Commit Messages

This repository uses [Conventional Commits](https://www.conventionalcommits.org/):

- `feat(lua): add interactive file picker action`
- `fix(router): compare block host_id against local server host_id`
- `docs(readme): document Homebrew tap installation`
- `build(homebrew): add Formula/rex-preview.rb`
- `test(e2e): verify plugin restart state recovery`
- `chore: update example fixtures`

Keep commit subjects imperative, lowercase, in English, and under 72 characters with no trailing period.

## Local Development & Testing

```sh
cargo test --locked
cargo build --locked --release
python3 tests/renderers.py
python3 tests/rex_e2e.py
```

`tests/rex_e2e.py` spawns an isolated temporary Rex Server instance in `/tmp` and never modifies your running Rex server or `~/.config/rex/init.lua`.
