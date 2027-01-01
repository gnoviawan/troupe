/**
 * How long a command may be sent again under the same `commandId` after the host
 * can have run it. It must stay below the time the host remembers an id:
 * `DEFAULT_RECEIPT_RETENTION_SECS` (`src-tauri/src/web/config.rs`) times
 * `BARE_HORIZON_FACTOR` (`src-tauri/src/web/command_ledger.rs`), 60 minutes. After
 * that the host takes the same id for a new command. The Rune client's twin is
 * `RESEND_WINDOW_MS` in `apps/rune/crates/client/src/ledger.rs`.
 */
export const RESEND_WINDOW_MS = 50 * 60_000

/** Whether the host can have forgotten a command it may have run at `since` (epoch ms). */
export function resendLapsed(since: number): boolean {
  return Date.now() - since > RESEND_WINDOW_MS
}

/**
 * The `/ws` commands that do harm when they run twice. The host knows the others
 * without the id, refuses the second run, or ends up the same after it
 * (`runs_twice_with_harm` in `apps/rune/crates/client/src/ws.rs`, which lists the
 * kinds only that client sends with an id, too).
 */
export const HARMFUL_TWICE: ReadonlySet<string> = new Set([
  'steer_prompt',
  'add_claude_account',
  'add_codex_account',
  'add_antigravity_account',
  'start_codex_account_login',
  'start_antigravity_account_login',
  'authenticate_agent'
])
