# Project Guidelines

## Git Commit Convention

Always follow **Conventional Commits 1.0.0** for every commit in this repository:

```text
<type>[optional scope][!]: <imperative description>

[optional body explaining why]

[optional footer(s), e.g. BREAKING CHANGE: ...]
```

Allowed types:
- `feat`: a new user-facing feature
- `fix`: a bug fix
- `docs`: documentation-only changes
- `refactor`: code restructuring without changing external behavior
- `perf`: performance improvements
- `test`: adding or updating tests
- `build`: build system, Cargo, or packaging/Homebrew changes
- `ci`: CI/CD and GitHub Actions workflow changes
- `chore`: maintenance tasks not affecting production code
- `style`: formatting or whitespace changes
- `revert`: reverting a previous commit

Rules:
- Use concise, imperative, lowercase English in the subject line (<= 72 chars, no trailing period).
- Keep commits atomic and scoped cleanly by concern.
- Never commit Chinese documentation text in `README.md`, `CONTRIBUTING.md`, or release docs (keep all documentation in English; CJK test fixtures under `examples/` and unit tests are intentional for UTF-8/display-width coverage).

## Verification Before Commit

Run before committing changes:
- `cargo test --locked`
- `cargo build --locked --release`
- `python3 tests/renderers.py`
- `python3 tests/rex_e2e.py` (when Rex Server 1.1.0-preview.4+ is available)
