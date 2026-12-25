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
- Check UI, textures, particles and trailer cuts by viewing screenshots and
  extracted video frames as images at 1280x800 and 1920x1080; OCR or pixel
  counts alone miss clipped buttons and ugly effects. Use the game's
  `--screenshot`/`--view`/`--job`/`--module`/`--step` flags and `tools/trailer.sh`.
- Screenshot, demo, record and benchmark modes must never write judgments,
  sidecars, settings or comments.
- A judgment revealed from the LLM verdict stays locked to its rating; closing
  or skipping after reveal must not allow a new blind judgment.
- Keep judging rules, scoring and exports in `ocr-core`; the game renders and
  dispatches. Letterboxed image drag mapping and key presses are tested at the
  real Bevy system level.
- Never POST, PUT or DELETE to a real openQA host from tests or local runs; use
  a local instance for end-to-end posting checks. Comments always end in
  `flag:verbatim` and notes are sanitized.
- `data/judgments.jsonl` and `./data` hold real data: back up before refreshes,
  test on temporary copies, never delete or rewrite them.
- OBS: `home:okurz:openqa-control-room` serves Tumbleweed, Slowroll and the
  `:Leap` subproject. A push to `main` vendors and triggers `_service`; writes
  to OBS need the user's `OSC_ALLOW_UNATTENDED_WRITES=1` scope; poll
  `osc results`, never `osc rbl` (it follows the running log and hangs).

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
