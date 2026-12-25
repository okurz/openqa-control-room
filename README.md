# openQA Control Room

![openQA Control Room](docs/control-room.png)

A 3D game in which players judge failed openQA jobs blind, mark the evidence
they used, then rate the `openqa-llm-investigate` verdict they saw. Players do
not know the LLM verdict until they commit to their own cause, evidence mark,
and severity; ratings are collected as evaluation data to improve
`openqa-llm-investigate`. Judgments stay local by default and can optionally be
published as a job comment, either manually or through opt-in automatic
posting enabled only by an explicit flag or in-game consent.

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

## Install on openSUSE Tumbleweed and Slowroll

Add the repository and install the package:

```sh
sudo zypper addrepo https://download.opensuse.org/repositories/home:/okurz:/openqa-control-room/openSUSE_Tumbleweed/ openqa-control-room
sudo zypper --gpg-auto-import-keys refresh
sudo zypper install openqa-control-room
```

Without `--gpg-auto-import-keys`, the first refresh asks
`Do you want to reject the key, trust temporarily, or trust always? [r/t/a/?] (r):`
and the default `r` rejects the project key; answer `a` instead.

`opi` also finds the package on Tumbleweed and Tumbleweed-Slowroll:

```sh
sudo zypper install opi
opi openqa-control-room
```

On Slowroll use the `openSUSE_Slowroll` repository path in the zypper commands.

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
- `--post-host HOST`: allow manual posting (`P` plus confirmation) of judgments as job comments to this host only.
- `--auto-post HOST`: explicitly opt in to automatic posting of each newly completed judgment to this host for this run and skip the first-judgment prompt. Off by default. Existing judgments are not posted; use `control-room post` for those.
- `--transport curl|openqa-cli|builtin`: posting transport (default: use `openqa-cli` when installed on `PATH`, otherwise the built-in signed HTTPS client). See [Send to openQA](#send-to-openqa-opt-in).
- `--demo`: play without writing judgments or posting.
- `--screenshot PATH [--view room|inspect|question|reveal|complete|marked|needle|dossier|auto-post-prompt] [--job ID] [--module NAME] [--step N]`:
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
- Completed judgment: `C` copies and opens the job page, `P` manually posts
  (with confirmation), `A` opens auto-post settings, `B` opens a prefilled
  product bug report when product defect is `yes`, and `T` opens a prefilled
  test issue report when the cause is test or infrastructure. `Esc` closes
  the view.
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

The dossier header also shows `Auto-post: on/off [A]`; `A` opens the auto-post
settings and consent screen. The same `A` key works from the completed
judgment screen.

### Send to openQA (opt-in)

Automatic posting is off by default. After rating, the game shows the exact
comment text from `render_judgment_comment`. `C` or "Copy to clipboard and open
job page" puts the comment on the clipboard and opens the job page in the
browser (`--host HOST`, default `https://openqa.opensuse.org`).

Manual posting is available only when started with `--post-host HOST`. `P`
asks for confirmation, `Y`/Enter posts and `Esc` cancels. Only that host is
contacted, on a background thread.

After the first completed judgment in an interactive persistent run, the game
asks once: "Post your judgments to openQA automatically?" The prompt shows
the target host, account/key source, transport, what is sent (one comment per
player and job, updated in place, with `flag:verbatim`, nothing else uploaded)
and the exact first judgment comment. `Y`/Enter or "Yes, enable and remember"
enables auto posting, remembers the answer, and queues that first judgment;
`N` or "No, don't ask again" persists the decline for that host; `Esc` or "Not
now" closes the prompt without remembering, so the next judgment asks again.
The answer persists in `<judgments>.posting.json` together with the host and
consent version; changing host or consent version asks again, and old sidecars
without the prompt fields still load. The prompt never appears in demo,
screenshot, record or benchmark runs, and `--auto-post HOST` skips it.

Automatic posting can also be changed later at any time:

- Press `A` in the dossier (or on a completed judgment) and use the auto-post
  settings screen. Consent shows the same host, account/key source, transport,
  what is sent and exact example comment text before enabling. `D` or
  `Disable auto-post` switches it off again; an unconsented or mismatched
  settings file is ignored.
- Start the game with `--auto-post HOST` for that run. This explicit flag
  enables auto posting immediately for newly completed judgments and skips
  the prompt.

Snapshots, imported judgment files and shipped data never enable automatic
posting; retries only come from the persistent outbox
(`<judgments>.outbox.json`) written by an opted-in session. After submit, each
newly completed judgment is posted without another dialog on a background
thread. The current status is shown non-blockingly as `Auto-post queued`,
`Auto-post posted` with an undo hint, or `Auto-post failed` with retry timing.
`Undo` means editing or deleting the comment on the openQA job page; the game
remembers the comment id and updates that comment instead of creating a
duplicate when you re-judge the same job. Skipped judgments and `--demo`,
`--screenshot`, `--record` and `--benchmark` runs never post.

The outbox retries offline failures with exponential backoff (15 s up to
900 s) and sends at most one post every 3 seconds. A successful entry is
removed only after its comment id is recorded in `<judgments>.comments.json`.
Existing judgments recorded before opting in are not posted automatically;
publish them explicitly with `control-room post --host HOST [--job ID]
[--dry-run]`, where dry-run prints only the exact comment texts.

Credentials are resolved from `OPENQA_API_KEY`/`OPENQA_API_SECRET` when set,
otherwise from `[host]` `key`/`secret` in
`$OPENQA_CONFIG/client.conf` or `~/.config/openqa/client.conf`
(`/etc/openqa/client.conf` is used by `openqa-cli` itself). They are never
logged or stored by the game. openQA's web UI only offers API keys to
operators; regular users do not get a key from the UI and can ask an operator
for an account/API key. Without credentials the game falls back to copying the
comment to the clipboard and opening the job page.

Transports:

- `builtin` (default when `openqa-cli` is not installed): the built-in client
  signs requests with X-API-Key/X-API-Microtime/X-API-Hash and sends the form
  over HTTPS.
- `openqa-cli` (default when installed): runs `openqa-cli api --host HOST -X
POST jobs/ID/comments text=...` or `-X PUT jobs/ID/comments/COMMENT_ID
text=...` with the comment as its own argv element and no shell.
- `curl`: configures headers through `curl --config -` on stdin, so the key
  and signature never appear in argv; the comment text is a separate
  `--data-urlencode` argv element and no shell is invoked.

### Reporting bugs and test issues from a completed judgment

The completed judgment panel offers report buttons and keys based on the
verdict. They only open a URL in the browser via the existing open-job path:
the game never sends HTTP POST requests, asks for tracker credentials, or
submits anything. Review and submit in the tracker yourself.

- `Report product bug [B]` appears when product defect is `yes`. It opens the
  Bugzilla `enter_bug.cgi` link that openQA's IssueReporter generates:
  `short_desc=[QE][Build BUILD] openQA test fails in MODULE`, a comment with
  openQA's generic-bug template plus a Control Room verdict section,
  `product` derived from `DISTRI`/`FLAVOR`/`VERSION` like
  `OpenSuseBugzillaUtils.pm` (for example `openSUSE Tumbleweed`, or
  `PUBLIC SUSE Linux Enterprise Server 15 SP3`), `bug_file_loc` set to the
  job step URL, `cf_foundby=openQA`, and `cf_blocker=Yes`.
- `Report test issue [T]` appears when the cause is test or infrastructure. It
  opens the Progress `openqatests/issues/new` URL with `issue[subject]` set to
  `test fails in MODULE`, the same template plus verdict as
  `issue[description]`, and `issue[category_id]=152`.
- The verdict section includes cause, evidence, product defect, severity,
  score, module/step, evidence location, optional note, job URL, LLM
  classification/summary, and rating. All query values are URL-encoded; notes
  are sanitized, stripped of control characters/newlines, and bounded to 500
  characters (LLM summaries to 1000). No API keys or credentials are included.

Differences from openQA's server-side IssueReporter values: the snapshot has
no job history, so "Fails since" uses the current job build and "Last good"
is `(unknown)`; `JOB_DESCRIPTION` may be absent, leaving the test suite
description empty instead of falling back to the scenario description. For
the `openqa` DISTRI the product bug button follows openQA's mapping to the
Progress `openqav3` new-issue URL. An unknown DISTRI falls back to the openQA
job step page instead of inventing a tracker URL.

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
  `<judgments>.posting.json` (auto-post enabled state, host, transport and
  consent record), `<judgments>.outbox.json` (pending retry queue and last
  post time),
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
- Manual posting: requires `--post-host HOST` at startup plus `P` and
  `Y`/Enter confirmation, and only the configured host is contacted.
- Automatic posting: off by default; offered once after the first completed
  judgment (answer remembered in `<judgments>.posting.json`), enabled by
  `--auto-post HOST` or in the in-game consent screen, and switchable off at
  any time. Each newly completed judgment's rendered comment
  (cause, evidence, product defect, severity, LLM rating, definitions version,
  and sanitized note) is sent to the consented host; the outbox retries
  offline failures without posting successful entries twice. Job snapshots,
  logs, screenshots, and local judgment files are never uploaded. The note
  field is included, so do not put personal data in it.
- `control-room post --host HOST [--job ID] [--dry-run]`: explicitly posts
  existing judgments from the judgments file; dry-run only prints the exact
  comment texts. Without `--dry-run` it contacts the given host using the
  selected transport.
- `--demo`, `--screenshot`, `--record` and `--benchmark` never write
  judgments or post comments.

## Commands

Fetch read-only job snapshots (defaults to https://openqa.opensuse.org, 2 requests per second):

```sh
cargo run -p ocr-cli -- fetch --limit 30 --data ./data
cargo run -p ocr-cli -- fetch --limit 30 --group 1 --host https://openqa.opensuse.org
cargo run -p ocr-cli -- fetch --refresh --data ./data
cargo run -p ocr-cli -- fetch --refresh --job 6425326 --data ./data
```

Publish existing judgments explicitly (dry-run prints only exact comment
texts; without it the same comment id is updated when present):

```sh
cargo run -p ocr-cli -- post --host https://openqa.opensuse.org --dry-run
cargo run -p ocr-cli -- post --host https://openqa.opensuse.org --job 6425326
cargo run -p ocr-cli -- post --host https://openqa.opensuse.org --transport builtin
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
- `posting`: `Poster`, `PostOptions`, `PostTransport` (`builtin`, `openqa-cli`,
  `curl`), `PostOutbox`, `PostingSettings`, `CommentIds`, credentials/source
  resolution, persistent retry backoff, rate limiting, and
  `existing_judgment_posts` for explicit CLI posting.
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
