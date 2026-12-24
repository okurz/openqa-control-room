# openQA Control Room Agent Guidelines

Rust workspace for a 3D judging game, its core judging library, and openQA
data tooling. Uses: Rust, cargo, rustfmt, clippy, gitlint, pre-commit.

## Build & Test Commands

- `make help`: list available targets.
- `make run`: play the game from `./data`.
- `make fetch`: fetch failed job snapshots into `./data`.
- `make tidy`: format code and apply clippy fixes.
- `make checkstyle`: run rustfmt, clippy with warnings as errors, lockfile, and
  rustdoc checks.
- `make test`: run tests and all style, security, and static checks.
- `make build`: build the project with the locked dependency set.
- `make coverage`: run tests with 100% line coverage gates for `ocr-core` and
  `ocr-cli`.

## Verification

- Always verify `make test` exits 0 and inspect the final output for failures.
- Do NOT suppress linter warnings or add exclusions just to bypass checks;
  refactor instead.
- Every behavior change needs corresponding test coverage. Prefer unit tests
  near pure logic and integration tests for the CLI and HTTP boundaries.
- Tests must not require a GPU or network access to openqa.opensuse.org; use
  local mock servers.
- Building the Bevy game needs the Linux alsa, udev, wayland, xkbcommon, and
  X11 headers.

## Maintainability

- Keep modules small and focused; prefer private helpers for internal logic.
- Comment only the _why_ of complex logic and external API constraints, never
  _what_ the code does.
- Keep test names self-explanatory instead of in-file comments.

## Commit Guidelines

- Use conventional commit titles; keep the subject within 50 columns and wrap
  the body at 80 columns.
- For non-trivial changes, state motivation, design choices, and user benefit
  in the body when the diff does not already make them obvious.

## Constraints

- Never commit tokens, openQA credentials, local judgment files, snapshots,
  audio exports, or state files.
- Never run commands that delete unversioned files without confirmation.
