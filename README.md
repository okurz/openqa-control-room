# openQA Control Room

A 3D game in which players judge failed openQA jobs and their LLM investigations.
The workspace contains the engine-independent `core` crate (`ocr-core`), the
`fetch`/`export` command-line tool (`ocr-cli`, binary `control-room`), and the
Bevy game (`game`, binary `control-room-game`).

License: Apache-2.0, see `LICENSE`.

## Play the game

```sh
cargo run -p ocr-game --release -- --data ./data
```

The game loads failed/softfailed job snapshots with an LLM comment from `--data`
and places one machine per job on the factory floor. Players are pseudonymous;
the name is generated on first start and stored in `~/.config/ocr-game/player`
unless `--player NAME` is given. Judgments are appended to
`--judgments` (default `./data/judgments.jsonl`).

Options:

- `--player NAME`: override the pseudonym.
- `--host HOST`: openQA host for job URLs (default `https://openqa.opensuse.org`).
- `--post-host HOST`: allow optional posting of judgments as job comments to this host only.
- `--demo`: play without writing judgments or posting.
- `--screenshot PATH [--view room|inspect|question|reveal|complete|marked|needle] [--job ID]`:
  render one view for a few frames, save a PNG and exit without writing judgments
  or posting. `needle` shows the large needle view with its areas.
- `--window WIDTHxHEIGHT`: window size, default `1280x800`.

### Controls (room)

- Click the window to capture the mouse, `Esc` releases it.
- `WASD` / arrow keys move, mouse looks around.
- Aim at a machine; the prompt shows its job. `E` inspects it.

### Controls (inspect view)

- `←` / `→` or buttons step to the previous/next timeline step; `[` / `]` go to
  the previous/next module. Module buttons in the timeline panel select a
  module and jump the log to its start.
- `N` switches the large evidence area between the screenshot and the needle
  image (same size, match/exclude area overlays on the needle). Both scale with
  the window. `Home` jumps the log to its start.
- The small needle panel is replaced by the large flip view; job facts use the
  full lower row.
- `L` cycles log sources (full autoinst log when present, module excerpts, serial log).
- Move the mouse over a panel and use the wheel to scroll logs, steps and facts.
  Logs render only visible lines and open at the first failure marker; steps list
  all timeline steps from the start with the first failed step selected.
- `--view marked` renders the evidence-marking view with a sample drag rectangle.
- `O` opens the job page in the browser; `Esc` or `E` returns to the room.
- `J` starts judging (unjudged jobs only).

### Judging a job

The flow is driven by `ocr_core::JudgmentSession`; the LLM comment stays hidden until Reveal.

- Question: `1`/`Y` = yes, `2`/`N` = no, `S` = skip (records no judgment).
- Evidence: click two log lines or drag a rectangle on the screenshot, then `Enter`
  to confirm (or `Backspace` to clear).
- Missing reason / severity: `1`, `2`, `3` or click.
- Blind complete: `R` reveals the LLM investigation.
- Rating: `C` cycles cause (consistent with the LLM cause), `B` toggles BISECT,
  `R` toggles Restart, `G` cycles reasons, `N` edits the note (Enter finishes),
  `Enter` submits.
- Outcome effects in the room: product defect `yes` spins a red alarm light,
  `no` puts the fire out, `unproven` leaves smoke (never shown as safe).
- `Esc` closes or leaves the current view without recording an unfinished judgment.

### Send to openQA (optional, never automatic)

After rating, the game shows the exact comment text from `render_judgment_comment`.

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

## Commands

Fetch read-only job snapshots (defaults to https://openqa.opensuse.org, 2 requests per second):

```sh
cargo run -p ocr-cli -- fetch --limit 30 --data ./data
cargo run -p ocr-cli -- fetch --limit 30 --group 1 --host https://openqa.opensuse.org
cargo run -p ocr-cli -- fetch --refresh --data ./data
cargo run -p ocr-cli -- fetch --refresh --job 6425326 --data ./data
```

`--refresh` enriches existing snapshot directories in place (full logs,
timeline modules and missing images) without deleting files or touching
`judgments.jsonl`; `--job ID` limits it to one job and also works for a
single initial fetch.

Export agreed judgments as JSON lines in the plan 029 schema:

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
serial log excerpt, and an ordered timeline of failing modules plus the passed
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
