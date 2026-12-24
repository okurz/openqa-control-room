# openQA Control Room

A 3D game in which players judge failed openQA jobs and their LLM investigations.
This repository currently contains the engine-independent `core` crate (`ocr-core`)
and the `fetch`/`export` command-line tool (`ocr-cli`, binary `control-room`).

License: Apache-2.0, see `LICENSE`.

## Commands

Fetch read-only job snapshots (defaults to https://openqa.opensuse.org, 2 requests per second):

```sh
cargo run -p ocr-cli -- fetch --limit 30 --data ./data
cargo run -p ocr-cli -- fetch --limit 30 --group 1 --host https://openqa.opensuse.org
```

Export agreed judgments as JSON lines in the plan 029 schema:

```sh
cargo run -p ocr-cli -- export --judgments ./data/judgments.jsonl \
    --audited audited.json --maintainer NAME --output rows.jsonl
```

Agreed means two distinct players with the same final cause, or a judgment by
`--maintainer NAME`. Audited entries keep their ticket-audited label; differing
game judgments are listed on stderr as conflicts.

## Data layout

```text
data/
  <job_id>/
    snapshot.json
    screenshots/<screenshot>.png
    needles/<needle>.png
```

`snapshot.json` holds job id, name, test, result, group, selected settings, fetch time,
novelty (`new`/`recurring`/`unknown`), the parsed LLM comment, failing modules with
their step details and relative screenshot/needle paths, a bounded ANSI-stripped
`autoinst-log.txt` excerpt around each module's failure (tail fallback), and a
bounded serial log excerpt.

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
- `snapshot`: `fetch_snapshots`, `load_snapshot`, `load_snapshots`, `Snapshot`,
  `strip_ansi`, `failure_excerpt`, `failure_excerpt_any`.
- `export`: `AuditedDataset`, `export_agreed_judgments`, `Conflict`, `ExportResult`.
