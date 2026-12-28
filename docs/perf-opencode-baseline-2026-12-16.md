# OpenCode baseline: cold start and streaming (2026-12-16)

Baseline for the OpenCode experience epic (#2954, issue #2950). Later PRs in
the epic quote these numbers as "before". Everything below was measured on one
Linux cloud container (4 vCPU, 15 GB), so compare only against runs taken the
same way.

## How to reproduce

```bash
cd src-tauri && cargo build --release --bin troupe-server --features standalone-server
cd .. && node tools/perf/cli.ts agent-latency --runs 3 --rate 200 --duration 5
node tools/perf/cli.ts agent-latency --runs 3 \
  --agent-command "$(command -v opencode)" --agent-args acp \
  --prompt "Without using any tools, write a 400-word essay about rivers."
```

`agent-latency` starts a fresh `troupe-server` per run and drives it over
`/ws`: `spawn_agent` → `create_session` (cold) → `subscribe` → `send_prompt`
→ `create_session` (warm). It reads the host's boundary logs
(`initialized in`, `mcp prepared in`, `session/new ready in`) from
`server.log`. It uses no browser, so these numbers exclude renderer cost.

Node 24 runs the toolkit, as `bun run perf` documents.

## Real agent: OpenCode 2.5.1 (`opencode acp`, built-in free model)

| metric | median | min | max |
|---|---|---|---|
| spawn_agent (spawn + initialize), ms | 621.6 | 599.9 | 621.6 |
| create_session cold, ms | 1057.9 | 976.1 | 1057.9 |
| create_session warm (same process and cwd), ms | 57.3 | 52.5 | 57.3 |
| send_prompt → first chunk, ms | 1316.4 | 999.3 | 1316.4 |
| send_prompt → turn end (about 400 words), ms | 5737.2 | 5160.0 | 5737.2 |
| message_chunk events per turn | 33 | 30 | 33 |
| /ws bytes per chunk | 746.1 | 387.3 | 746.1 |

Host boundary logs, first session of each run, median: `initialize` 592 ms,
MCP preparation 0 ms, `session/new` 1052 ms, of which 1044 ms was spent in the
agent and 8 ms in the host.

## Fake agent (`tools/perf/fake-agent`, 200 updates/s for 5 s, seed 42)

| metric | median | min | max |
|---|---|---|---|
| spawn_agent (spawn + initialize), ms | 47.3 | 42.1 | 74.8 |
| create_session cold, ms | 3.5 | 3.0 | 5.3 |
| send_prompt → first chunk, ms | 52.8 | 52.3 | 53.5 |
| message_chunk events | 1000 | 1000 | 1000 |
| /ws frames during turn | 1003 | 1003 | 1003 |
| /ws bytes per chunk | 329.0 | 329.0 | 329.0 |

## Findings

Each finding is labeled measured or inferred.

- **Cold start is OpenCode's own startup, not Troupe's (measured).** The host
  adds about 8 ms to `session/new`. The visible cost is OpenCode's `initialize`
  (about 0.6 s) plus its first `session/new` in a directory (about 1 s). A
  second session in the same process and cwd takes about 55 ms. Pre-warming the
  process and one session per project should therefore turn about 1.6 s of
  waiting into about 50 ms (inferred from the warm number).
- **The 25 s `session/new` from OpenCode 1.18 is gone (measured).** It was
  recorded in `docs/qa-report-2026-09-15.md`.
- **OpenCode streams coarse chunks (measured):** about 30 chunks for a
  400-word reply. Each chunk is still its own `/ws` frame (the fake agent's
  1000 chunks arrived as 1003 frames). For OpenCode, merging chunks on the
  server is low value; it matters for agents that stream per token.
- **The model list is large (measured).** OpenCode advertises 181 models.
  Each new session persists a `session_created` record of about 37 KB. One
  run also persisted a `config_options_update` of about 19.5 KB mid-turn. That
  was a real change: OpenCode moved the session's default model. OpenCode did
  not echo the options after `session/set_config_option` (model and mode), or
  after a prompt. Dropping repeated option updates on the host would therefore
  not help OpenCode.
- **Built-in commands (measured):** OpenCode's `available_commands_update`
  already carries `init`, `review`, `goal`, `automation`, `compact`,
  `opencode`, `report` and `browser`. Troupe does not need its own `/init`.
- **Advertised extensions (measured):** `initialize` reports
  `_meta.steering.supported: true` and
  `agentCapabilities._meta["opencode/child-session-updates"]: true`. With
  `auth.terminal`, the login method arrives as `type: "terminal"`,
  `args: ["--login"]`.

## Not covered here

- Renderer cost: use `stream-storm` or the browser lane.
- The Gap → snapshot count on a throttled socket: this lane reads as fast as
  the server writes.
- Cold start through the warm pool that the renderer drives: this lane calls
  the server directly.
