# Security policy

## Reporting a vulnerability

Do not open a public issue for security problems. Report suspected
vulnerabilities privately through GitHub Security Advisories for
`okurz/openqa-control-room`:

https://github.com/okurz/openqa-control-room/security/advisories/new

Include the affected version or commit, a concise description, reproduction
steps with secrets removed, and any suggested mitigation. Never paste openQA
API keys or secrets from `~/.config/openqa/client.conf`, job comments, or
unredacted snapshots and judgments into reports.

## Supported versions

Security fixes land on `main`. Older commits or tags are not maintained
separately unless explicitly stated in release notes.

## Credential and data handling

- openQA API credentials come from `~/.config/openqa/client.conf` and must not
  be world-readable; use mode `0600` locally. The game never logs or stores
  them.
- Comments are posted only when the game is started with `--post-host HOST`,
  after an explicit confirmation, and only to that host. Copying a comment or
  opening a job page is always an explicit player action.
- Never commit credentials, published comment id sidecars, judgment files,
  snapshots, or state files. Rotate a leaked openQA API key in the source
  system and remove stale copies from local files and reports.
- Local judgments and optional posted comments can contain notes, log line
  references, and player pseudonyms. Redact them from issues and logs, and
  report their disclosure through the same private advisory channel.
