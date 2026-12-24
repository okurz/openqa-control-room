# openQA Control Room

![openQA Control Room](docs/control-room.png)

A 3D game in which players judge failed openQA jobs blind, mark the evidence
they used, then rate the `openqa-llm-investigate` verdict they saw. Players do
not know the LLM verdict until they commit to their own cause, evidence mark,
and severity; ratings are collected as evaluation data to improve
`openqa-llm-investigate`. Judgments stay local by default and can optionally be
published as a job comment for other players to review.

The workspace contains the engine-independent `core` crate (`ocr-core`), the
`fetch`/`export`/`audio` command-line tool (`ocr-cli`, binary `control-room`),
and the Bevy game (`game`, binary `control-room-game`).

## Requirements and install

- Rust 1.97.1 or newer (Bevy 0.20.1 MSRV; CI also checks 1.97.1).
- Linux development packages for Bevy plus a working GPU/display driver.
- Network access to an openQA host only for fetching snapshots and optional
  comment operations.

openSUSE Tumbleweed:

```sh
sudo zypper install cargo rust gcc pkgconf-pkg-config alsa-devel \
    systemd-devel wayland-devel libxkbcommon-devel libX11-devel
```

Ubuntu/Debian:

```sh
sudo apt-get install build-essential pkg-config libasound2-dev libudev-dev \
    libwayland-dev libxkbcommon-dev libx11-dev
```

Build with the locked dependency set:

```sh
make build
```

## Install on openSUSE Tumbleweed

Add the repository and install the package:

```sh
sudo zypper addrepo https://download.opensuse.org/repositories/home:/okurz:/openqa-control-room/openSUSE_Tumbleweed/ openqa-control-room
sudo zypper --gpg-auto-import-keys refresh
sudo zypper install openqa-control-room
```

Without `--gpg-auto-import-keys`, the first refresh asks
`Do you want to reject the key, trust temporarily, or trust always? [r/t/a/?] (r):`
and the default `r` rejects the project key; answer `a` instead.

`opi` also finds the package on Tumbleweed:

```sh
sudo zypper install opi
opi openqa-control-room
```

`opi` queries the OBS project matching the running distribution. On
Tumbleweed-Slowroll it searches `openSUSE:Slowroll` and does not list the
package, which is published for `openSUSE_Tumbleweed`; use the zypper commands
above there.

Fetch snapshots and start the game:

```sh
control-room fetch --limit 10
control-room-game
```

Without a `./data` directory, the binaries use
`~/.local/share/openqa-control-room`.

## Quick start

From a fresh clone:

```sh
git clone https://github.com/okurz/openqa-control-room.git
cd openqa-control-room
make fetch   # fetch failed job snapshots into ./data
make run     # start the control room game
```

`make fetch` runs the read-only fetch (`cargo run -p ocr-cli --release --
fetch --limit 3 --data ./data`; use `make fetch LIMIT=30` for a larger set)
and stores snapshots under `./data`, which is ignored by git. `make run` starts
the game from `./data`. Before fetching, or
with an empty `./data`, the game stays playable and shows a status message
telling you to fetch snapshots; the same status reports how many failed jobs
were loaded and the current player pseudonym.

Extra fetch options:

```sh
cargo run -p ocr-cli -- fetch --limit 30 --group 1 --data ./data
cargo run -p ocr-cli -- fetch --limit 30 --job 6425326 --data ./data
cargo run -p ocr-cli -- fetch --refresh --data ./data
cargo run -p ocr-cli -- fetch --refresh --job 6425326 --data ./data
```

Use `--host HOST` for another openQA instance (default
`https://openqa.opensuse.org`). `--refresh` enriches existing snapshot
directories in place (full logs, timeline modules and missing images) without
deleting files or touching `judgments.jsonl`; `--job ID` limits it to one job
and also works for a single initial fetch.

The game loads failed/softfailed job snapshots with an LLM comment from
`--data` and places one machine per job on the factory floor. Players are
pseudonymous; the name is generated on first start and stored in
`~/.config/ocr-game/player` unless `--player NAME` is given. Judgments are
appended to `--judgments` (default: `judgments.jsonl` in the data directory,
`./data` when present or `~/.local/share/openqa-control-room`).

Game options:

- `--player NAME`: override the pseudonym.
- `--host HOST`: openQA host for job URLs (default `https://openqa.opensuse.org`).
- `--post-host HOST`: allow optional posting of judgments as job comments to this host only.
- `--demo`: play without writing judgments or posting.
- `--screenshot PATH [--view room|inspect|question|reveal|complete|marked|needle|dossier] [--job ID] [--module NAME] [--step N]`:
  render one view for a few frames, save a PNG and exit without writing
  judgments or posting. Audio is silent in screenshot mode.
- `--window WIDTHxHEIGHT`: window size, default `1280x800`.
- `--import FILE`: add another player's judgments JSON-lines file to the
  leaderboard and comparison (can be repeated).
- `--fire sparkles|flames|escalate`: fire effect for unjudged machines,
  default `escalate`. `sparkles` keeps the original sparkle particles;
  `flames` shows the layered flame billboards; `escalate` starts with
  sparkles and switches to flames after idle time.
- `--escalate-after SECONDS`: idle seconds before escalation, default `420`
  (7 minutes). Any movement, mouse look, key, click or scroll resets the
  idle timer, including in inspect, judge and dossier views. Paused or
  unfocused window time counts as idle. Escalation spreads machine by
  machine over a few seconds with a faint crackle increase and one short
  cue, and any input calms it back to sparkles over a few seconds. It never
  affects score or stored data.

## Controls

### Room

- Click the window to capture the mouse, `Esc` releases it.
- `WASD` / arrow keys move, mouse looks around.
- Aim at a machine; the prompt shows its job. `E` inspects it.
- `Tab` toggles the dossier screen; `M` mutes/unmutes audio (not while typing
  a note); `,`/`.` adjust music volume and `-`/`=` adjust effects volume.
- `J` starts judging (unjudged jobs only).

### Inspect view

- `←` / `→` or buttons step to the previous/next timeline step; `[` / `]` go to
  the previous/next module. Module buttons in the timeline panel select a
  module and jump the log to its start.
- `N` switches the large evidence area between the screenshot and the needle
  image (same size, match/exclude area overlays on the needle). Both scale with
  the window. `Home` jumps the log to its start.
- `L` cycles log sources (full autoinst log when present, module excerpts,
  serial log).
- Move the mouse over a panel and use the wheel to scroll logs, steps and
  facts. Logs render only visible lines and open at the first failure marker;
  steps list all timeline steps from the start with the first failed step
  selected.
- `O` opens the job page in the browser; `Esc` or `E` returns to the room.

### Judging a job

The flow is driven by `ocr_core::JudgmentSession`; the LLM comment stays hidden
until Reveal.

- Question: `1`/`Y` = yes, `2`/`N` = no, `S` = skip (records no judgment).
- Evidence: click two log lines or drag a rectangle on the screenshot, then
  `Enter` to confirm (or `Backspace` to clear). Evidence also records the
  module and step when available.
- Missing reason / severity: `1`, `2`, `3` or click.
- Blind complete: `R` reveals the LLM investigation.
- Rating: `C` cycles cause (consistent with the LLM cause), `B` toggles BISECT,
  `R` toggles Restart, `G` cycles reasons, `N` edits the note (Enter finishes),
  `Enter` submits.
- Outcome effects in the room: product defect `yes` spins a red alarm light,
  `no` puts the fire out, `unproven` leaves smoke (never shown as safe).
- `Esc` closes or leaves the current view without recording an unfinished
  judgment.

### Sound

All audio is synthesized in code: an original 1960s spy lounge loop (walking
bass, brushed swing, vibes/electric piano chords, occasional tremolo guitar or
muted brass) lasting six minutes with section variation, plus short quiet
effects (footsteps, aim/inspect, button, evidence mark, reveal sting, alarm
cue, fire-out hiss, smoke, achievement, spatial fire crackle). Music ducks
while inspecting or judging. Audio is silent in screenshot mode, and a
missing audio device does not crash the game. Music/effects volume and mute
persist in `<judgments>.audio.json` next to the judgments file. Keys `M`,
`,`, `.`, `-`, `=` adjust these settings and are also shown in the dossier.

### Progression and dossier

The dossier (`Tab`) shows personal highscore, score breakdown, spy rank,
achievements, a local/imported/published leaderboard, and comparison with
other players for jobs you judged. Scoring never rewards speed or agreeing or
disagreeing with the LLM; skips and insufficient evidence give zero; re-judging
keeps the best per-case score so points cannot be farmed. Achievements cover
first case, evidence in a passed module before failure, log and screenshot
evidence, honest insufficient evidence, many test groups, blind agreement with
another player, and publishing a judgment.

`Refresh comments [R]` in the dossier fetches other players' published
`**Control Room judgment**` comments from the configured openQA host using
GET only, in a background thread. Both the old single-newline comment format
and the new bullet list format are parsed; the openQA comment author maps to
the player. Other players' judgments for a job are shown only after you judged
that job. Agreement means two distinct players recorded the same cause and
evidence; it is not truth and is not a majority vote.

### Send to openQA (optional, never automatic)

After rating, the game shows the exact comment text from
`render_judgment_comment`.

- `C` or "Copy to clipboard and open job page" puts the comment on the clipboard
  and opens the job page in the browser (`--host HOST`, default
  `https://openqa.opensuse.org`).
- API posting is available only when started with `--post-host HOST`, never in
  `--demo` or `--screenshot` mode. `P` asks for confirmation, `Y`/Enter posts and
  `Esc` cancels. Only that host is contacted, on a background thread.
- Credentials come from `~/.config/openqa/client.conf` and are never logged or
  stored by the game. Without credentials (`MissingCredentials`) the game copies
  the comment to the clipboard and opens the job page instead.
- The returned comment id is remembered in `<judgments>.comments.json`; posting
  again for the same player and job updates that comment instead of creating a
  second one.

### Recording and benchmarking

- `--record DIR`: record the deterministic trailer sequence to frames and an
  audio mix in `DIR` with a fixed 30 fps timestep, demo-only player/score data
  and silent audio playback. Never writes judgments.
- `--benchmark SECONDS`: measure warm frame time at the current window size
  and exit (audio silent, vsync off).

### Visuals and trailer

All world textures are generated in code with mipmaps: worn floor plates with
grooves and bolts, wall panels, calm brushed/painted machine metal with panel
seams, bolts and vents, hazard stripes, monitor scanlines, plus three machine
finishes. Default fire restores the earlier sparkle particles and bright room
lighting; the optional flame style uses overlapping camera-facing additive
billboards with a procedural soft flame/noise sprite that rises, shrinks,
flickers and shifts from white-yellow to deep red, with fewer small embers
and dark smoke wisps. Smoke states show dark smoke columns, extinguished
machines show pale steam and a green beacon, and alarm states show rotating
red beams and lights. Additional effects include dust motes, light shafts,
bloom, vignette and fog. UI panels keep their opaque backgrounds and readable
text.

`tools/trailer.sh` builds the release game, records the 75 s scripted trailer
with in-game captions and smooth zoom/pan over the screenshot, earlier log
line, needle, dependency popup, LLM text, rating panel and dossier, shows the
evidence rectangle grow and confirm over the loading screen, moves a visible
cursor to click the question, rating and submit buttons, holds the product
defect alarm in the room with a slowly pulling-back camera and alarm cues,
uses short fades between segments, uses sparkles with a short `Ignore it for
too long...` escalation gag before the end card, synthesizes soundtrack and
effect cues with fade-in/out tails, encodes `data/video/control-room-trailer.mp4`
with libopenh264/AAC/yuv420p faststart, and writes a 6 s contact sheet plus
three full-size room frames to `/tmp/opencode/trailer-frames/`.

## Privacy

Everything is local unless you explicitly request a network operation. No
telemetry is collected.

Stored locally:

- Fetched snapshots under `./data/<job_id>/`: `snapshot.json`, logs, and
  screenshot/needle images. `snapshot.json` includes job metadata, selected
  settings, timeline modules, parsed LLM comment, and bounded log excerpts.
- Judgments in `./data/judgments.jsonl` (or `--judgments`): player pseudonym,
  job id and test name, blind and final cause, evidence and evidence mark (log
  file/line range or screenshot area with module and step), missing reason,
  severity, ratings of the LLM verdict, optional note, and definitions version.
- Sidecar files next to the judgments file: `<judgments>.comments.json`
  (published comment id keyed by host, player, and job),
  `<judgments>.progress.json` (revealed-but-unrated progress), and
  `<judgments>.audio.json` (music/effects volume and mute).
- The pseudonym in `~/.config/ocr-game/player`.
- openQA API credentials are read from `~/.config/openqa/client.conf` only
  when needed and are never logged, copied, or stored by the game.

Sent only on request:

- `fetch` / `fetch --refresh`: read-only GET requests to the configured openQA
  host (default `https://openqa.opensuse.org`) to download job data, logs, and
  images.
- `Refresh comments [R]` in the dossier: read-only GET requests to the
  configured openQA host for job comments.
- Copy/open job page: opens the job URL in your browser; copying to the
  clipboard is local.
- Posting a comment: requires `--post-host HOST` at startup plus `P` and
  `Y`/Enter confirmation. The rendered comment (cause, evidence, product defect,
  severity, LLM rating, definitions version, and sanitized note) is sent to that
  host using `~/.config/openqa/client.conf` credentials. Job snapshots, logs,
  screenshots, and local judgment files are never uploaded. The note field is
  included, so do not put personal data in it.
- `--demo` and `--screenshot` never write judgments or post comments.

## Commands

Fetch read-only job snapshots (defaults to https://openqa.opensuse.org, 2 requests per second):

```sh
cargo run -p ocr-cli -- fetch --limit 30 --data ./data
cargo run -p ocr-cli -- fetch --limit 30 --group 1 --host https://openqa.opensuse.org
cargo run -p ocr-cli -- fetch --refresh --data ./data
cargo run -p ocr-cli -- fetch --refresh --job 6425326 --data ./data
```

Render the synthesized music and every effect to WAV files and print their
peak/RMS levels:

```sh
cargo run -p ocr-cli -- audio --out /tmp/ocr-audio
```

Export agreed judgments as JSON lines:

```sh
cargo run -p ocr-cli -- export --judgments ./data/judgments.jsonl \
    --audited audited.json --maintainer NAME --output rows.jsonl
```

Agreed means two distinct players with the same blind cause and evidence, or a
judgment by `--maintainer NAME`. Export uses the blind cause. If agreeing
players differ in severity, severity is exported as `unknown`; differing
reason ratings omit `reason_rating`. Audited entries keep their ticket-audited
label; differing game judgments are listed on stderr as conflicts.

## Data layout

```text
data/
  <job_id>/
    snapshot.json
    autoinst-log.txt
    screenshots/<screenshot>.png
    needles/<needle>.png
```

`snapshot.json` holds job id, name, test, result, group, selected settings, fetch time,
novelty (`new`/`recurring`/`unknown`), the parsed LLM comment, failing modules with
their step details and relative screenshot/needle paths, a bounded ANSI-stripped
`autoinst-log.txt` excerpt around each module's failure (tail fallback), a bounded
serial log excerpt, and an ordered timeline of failing modules plus all executed
modules before the last failure (each with steps, tags, log line ranges and
unique screenshot/needle paths). The full ANSI-stripped log is stored once in
`autoinst-log.txt` beside `snapshot.json`.

## Core API (`ocr-core`)

- `taxonomy`: `Cause`, `Evidence`, `MissingReason`, `Severity`, `ProductDefect`,
  `Novelty`, `QUESTIONS` (data-driven definitions/examples), `derive_product_defect`,
  `DEFINITIONS_VERSION`.
- `judgment`: `JudgmentSession` state machine (`answer`, `mark_evidence`,
  `choose_missing_reason`, `choose_severity`, `skip`, `reveal`, `rate`,
  `cause_matches_llm`), blind-phase enforcement, `Judgment` (blind cause and final
  cause), `Rating`, `score`, JSON-lines `append_judgment`/`load_judgments`.
- `comment`: `parse_llm_comment`, `render_judgment_comment`, `sanitize_note`,
  `filter_comments_for_player`, `is_llm_comment`, `is_control_room_comment`.
- `client`: `OpenQaClient` read endpoints, API credentials from
  `~/.config/openqa/client.conf`, HMAC-SHA1 request signing, `create_comment`,
  `update_comment`, `upsert_comment`.
- `snapshot`: `fetch_snapshots`, `refresh_snapshots`, `load_snapshot`, `load_snapshots`,
  `load_snapshots_lenient`, `Snapshot`, `TimelineModule`, `strip_ansi`,
  `failure_excerpt`, `failure_excerpt_any`.
- `export`: `AuditedDataset`, `export_agreed_judgments`, `Conflict`, `ExportResult`.
- `audio`: `synthesize_music`, `synthesize_effect`, `SoundEffect`, `AudioBuffer`,
  `AudioSettings`, `audio_settings_path`, `export_audio`.
- `progression`: `evaluate_progress`, `leaderboard`, `compare_job`, `compare_jobs`,
  `published_judgments_from_comments`, `parse_published_judgment`, `JobContext`,
  `ProgressReport`, `AchievementId`, `ScoreBreakdown`, `rank_title`.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for setup, checks, commit expectations,
and [SECURITY.md](SECURITY.md) for private vulnerability reporting and
credential handling. Run `make help` for available targets.

MSRV is Rust 1.97.1 (required by Bevy 0.20.1).

```sh
make test        # tests, style, security, YAML/Actions checks
make checkstyle  # formatting, Clippy, lockfile, rustdoc checks
make coverage    # 100% line coverage gates for ocr-core and ocr-cli
make tidy        # format and apply Clippy fixes
make setup-hooks # install pre-commit hooks
```

Static checks need `yamllint` and `actionlint`; security checks need
`cargo-deny`; coverage needs `cargo-llvm-cov`. CI installs pinned versions.

## License

Apache-2.0, see [LICENSE](LICENSE). The bundled Hack font in
`game/assets/fonts/` is covered by
[game/assets/fonts/Hack-LICENSE.md](game/assets/fonts/Hack-LICENSE.md).
