# Contributing

## Prerequisites

- Rust 1.97.1 or newer (MSRV; CI also checks 1.97.1).
- Linux development packages for Bevy: alsa, udev, wayland, xkbcommon, and
  X11 headers (see [README.md](README.md#requirements-and-install)).
- `cargo-deny` for security checks, plus `yamllint` and `actionlint` for static
  asset checks. `cargo-llvm-cov` runs the coverage gate. CI installs pinned
  versions of these tools.

## Local checks

`make test` is the canonical quality gate for local and CI use:

```sh
make test        # unit/integration tests, style, security, static checks
make checkstyle  # rustfmt, Clippy with warnings denied, lockfile, rustdoc
make coverage    # 100% line coverage gate for ocr-core and ocr-cli
make tidy        # format and apply Clippy fixes
make setup-hooks # install pre-commit hooks
```

CI invokes the same Makefile targets (`check-fmt`, `check-clippy`,
`check-lock`, `check-doc`, `test-unit`, `check-msrv`, `check-static`,
`coverage`) plus `cargo-deny` and commit-range linting. Keep checks green in CI
without suppressing warnings or weakening tests.

## Commit and PR expectations

- Use Conventional Commits; `gitlint` lints commits locally and in CI. Keep
  commit subjects within 50 columns and explain motivation/design/user impact
  when the diff does not show it.
- Sign commits as configured in this checkout.
- Keep changes atomic; every behavior change needs tests. Do not make live
  openQA, LLM, or other network calls in tests.
- PRs should describe motivation, network/write impact, and verification
  (`make test`). Mergify evaluates PR merge conditions from `.mergify.yml`;
  required checks include commit lint, fmt, clippy, test, security, static,
  coverage, and MSRV jobs.
- Never commit openQA API credentials (`~/.config/openqa/client.conf`), tokens,
  local snapshots, judgment files, or state files. Redact credentials and
  personal data from issues and logs.

## OBS package

Every push to `main` runs `.github/workflows/obs.yml`. The workflow vendors the
locked crates, uploads `vendor.tar.zst` to the `vendor` GitHub release, then
triggers the OBS source service for `home:okurz:openqa-control-room` with the
`OBS_TRIGGER_TOKEN` repository secret. OBS rebuilds from `packaging/obs` and
publishes the repository used in the README install commands.

## Documentation and design

- `README.md`: gameplay, controls, data layout, CLI usage, and privacy model.
- `SECURITY.md`: private vulnerability reporting and credential handling.

When changing snapshot, judgment, or comment formats, update the README,
affected tests, and keep backward compatibility where possible.
