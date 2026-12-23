# Bug catalog

One row per non-merge commit on `dev` whose subject starts with `fix`, as of `e7827efab` (888 commits). Tracked by #3012 (epic #3016).

Rows were first classified by which paths each commit touched (`scripts/quality/classify-fixes.py`). Every row is reviewed by hand before its status becomes final.

## Status values

- **in scope / todo**: needs a property test
- **tested**: the test exists, and fails without the fix
- **no property**: there's nothing to state as a property; the reason is given
- **skipped**: out of scope; the reason is given
- **needs Rune check**: a renderer-only fix; it's in scope only if `apps/rune/crates/model` has the same logic
- **needs review**: the path-based classification wasn't enough
- **partial**: one part of the fix is tested (the Test cell names it); the rest is still todo in the unit noted in the Property cell

Status, Property and Test are filled in by hand. Rerunning the script keeps them.

## Totals

- in scope: 458
- needs Rune check: 327
- needs review: 78
- skipped: 25
  - skipped, CI only: 12
  - skipped, landing (out of scope): 7
  - skipped, tooling/scripts only: 3
  - skipped, no files: 2
  - skipped, CSS only: 1

Progress on rows that aren't skipped: no property 3, partial 77, tested 25, todo 758.

## Rows

| Commit | Date | PR | Area | Class | Status | Property | Test | Subject |
|---|---|---|---|---|---|---|---|---|
| `f542cac9e` | 2026-12-18 | #3002 | rune | in scope | todo |  |  | fix(rune): know this computer's host id at launch so it never connects to itself (#3002) |
| `83e263bd9` | 2026-12-18 | #3001 | remote | in scope | todo |  |  | fix(remote): read the agent catalog over the control socket on relay routes (#3001) |
| `145110517` | 2026-12-17 |  | ci | skipped | CI only |  |  | fix(ci): give Windows Rune tests an 8 MiB stack |
| `9021cd24e` | 2026-12-17 |  | rail | needs review | todo |  |  | fix(rail): pass the peek flag when a folder test opens the chat menu |
| `f1ac607a1` | 2026-12-17 |  | rail | in scope | todo |  |  | fix(rail): omit pin and move on a peek row, and ignore extra Alt modifiers |
| `8ad10d45b` | 2026-12-17 |  | sidebar | in scope | todo |  |  | fix(sidebar): read a missed frame after a dropped arrangement |
| `cffba6c78` | 2026-12-17 | #2987 | remote | in scope | partial | wire: a status from a host without `linkLost` reads as not lost (tested). UI: P1.2 | `crates/troupe-protocol/src/ws/compat_tests.rs` | fix(remote): show a lost Connect link with Link again instead of Connecting forever (#2987) |
| `4f9ef0ada` | 2026-12-17 | #2993 | remote | in scope | partial | wire: `devices.restore` and `devices.forget` map to exactly one request (tested). Device restore and forget: P1.5 | `crates/troupe-protocol/src/wire_names_tests.rs` | fix(remote): list removed devices and show one writes value on Remote access (#2993) |
| `576a3bde2` | 2026-12-17 | #2990 | fs-watch | in scope | todo |  |  | fix(fs-watch): keep the watch-limit backoff across reconnects and log it once (#2990) |
| `1942d7f4d` | 2026-12-17 | #2988 | remote | in scope | todo |  |  | fix(remote): stop and refuse public tunnels while End-to-end encrypted only is on (#2988) |
| `1b48f3372` | 2026-12-17 | #2994 | remote | in scope | todo |  |  | fix(remote): keep hidden web sessions alive and make offline Reconnect reach the host (#2994) |
| `551d74d07` | 2026-12-17 | #2972 | rune | in scope | todo |  |  | fix(rune): make Computer Use and the agent browser work in Rune desktop (#2972) |
| `a6ce3b203` | 2026-12-17 | #2991 | remote | in scope | todo |  |  | fix(remote): hold device-session HTTP until /ws signs the device in (#2991) |
| `838ea319a` | 2026-12-17 | #2992 | remote | in scope | partial | Rune's route-race refusal (is_route_refusal) matches React's ROUTE_RACE_REFUSALS for every code as the host sends it, the AUTH_* trust refusals of a revoked key included, and for unreachable-route codes and near-misses (tested against React's list, printed with Bun); a listed code in another letter case differs (#3253). Dropping the key and stopping the race, the host switcher and the offline screen: example tests only | `a_code_as_the_host_sends_it_is_a_refusal_as_in_react` in `apps/rune/crates/client/src/raced_ws_props_tests.rs` | fix(remote): drop a revoked device key and stop retrying (#2992) |
| `4e48a3a36` | 2026-12-17 | #2989 | connect | in scope | todo |  |  | fix(connect): computer list loading state and web-client toasts (#2989) |
| `15e44af05` | 2026-12-16 |  | - | in scope | partial | the Rail filter trims the query exactly as JavaScript's trim does (all Unicode scalars checked), a query from any name in any case finds its owner (a folder with no chats included) with ids in project order, and a query in no name matches nothing (tested). Focus return, toggle visibility, held folds and drops: P1.2 | `the_query_is_trimmed_as_javascript_trims_it`, `a_query_from_any_name_finds_its_owner`, `a_query_in_no_name_matches_nothing` in `apps/rune/crates/model/src/sidebar_layout/filter_props_tests.rs` | Fix Rail filter review findings in both clients |
| `ef64e4723` | 2026-12-16 |  | rail | in scope | todo |  |  | fix(rail): match the needs-you count to drawn rows; keep renamed rows shown |
| `2bb2771bf` | 2026-12-16 | #2957 | rune | in scope | todo |  |  | fix(rune): sidebar layout sync review round 5 (#2957) |
| `ce9c55e7b` | 2026-12-16 |  | rail | in scope | todo |  |  | fix(rail): keep row keys to rail rows, collapsed rows and focus on archive |
| `b864d3c7b` | 2026-12-16 | #2957 | sidebar | in scope | tested | folding or unfolding any projects never changes the project order | `folding_never_changes_the_project_order` in `apps/rune/crates/model/src/sidebar_layout/props_tests.rs` | fix(sidebar): folding an unplaced project keeps the project order (#2957) |
| `219cbe530` | 2026-12-16 | #2957 | sidebar | in scope | tested | a chat move into a folder that is gone changes nothing | `a_move_into_a_folder_that_is_gone_changes_nothing` in `apps/rune/crates/model/src/sidebar_layout/props_tests.rs` | fix(sidebar): a move into a folder that is gone changes nothing (#2957) |
| `df70c48e0` | 2026-12-16 | #2957 | sidebar | needs Rune check | todo |  |  | fix(sidebar): React layout sync review round 5 (#2957) |
| `57780aa9f` | 2026-12-16 | #2957 | sidebar | in scope | todo |  |  | fix(sidebar): review round 4 on the shared layout sync (#2957) |
| `99fe99442` | 2026-12-16 | #2957 | sidebar | in scope | todo |  |  | fix(sidebar): review round 3 on the shared layout sync (#2957) |
| `57d30d2a7` | 2026-12-16 | #2957 | rune | in scope | todo |  |  | fix(rune): rail arrange logs name no chat id (#2957) |
| `0678b0f2d` | 2026-12-16 | #2957 | sidebar | in scope | todo |  |  | fix(sidebar): later versions, stale acks and remote arrangement changes are never written over (#2957) |
| `7824483fb` | 2026-12-16 | #2957 | rune | in scope | todo |  |  | fix(rune): a refused arrangement leaves the project store at once (#2957) |
| `77a056485` | 2026-12-16 | #2957 | sidebar | in scope | partial | In Rune's model, folding or unfolding holds for each named project in one op, even one with no entry yet, and dropping a fold leaves no entry that holds nothing, with every other project's entry unchanged (tested). The held sync record taking ops, and peek and Show more following it, live in the app crates and React: not covered | `a_fold_holds_for_every_named_project`, `dropping_a_fold_leaves_no_empty_entry` in `apps/rune/crates/model/src/sidebar_layout/props_tests.rs` | fix(sidebar): folds place in one op, held record takes ops, peek and Show more follow it (#2957) |
| `058ce8adb` | 2026-12-16 | #2957 | sidebar | in scope | partial | Rune's sidebar sync, against a simulated host that handles reads and compare-and-set writes in any order and sends on one ordered socket: with no other device writing, its own echoes never put an older order over the latest edit, and the host ends with it; with another device writing, the device ends showing what the host holds (tested). Failed reads and imports, unsupported versions, unreadable prefs and React's half: not covered here (React: its vitest suite) | `own_echoes_never_put_an_older_order_over_the_latest_edit`, `the_device_shows_what_the_host_holds_once_quiet` in `apps/rune/crates/app/src/sidebar_sync_props_tests.rs` | fix(sidebar): sync holds store edits over echoes, checks newer writes, deleted and later records (#2957) |
| `60895018e` | 2026-12-16 | #2957 | sidebar | in scope | tested | unpinned chats sort by `order_key`, chats in a folder by `folder_key`, each falling back to activity | `each_chat_list_sorts_by_its_own_key` in `apps/rune/crates/model/src/sidebar_layout/props_tests.rs` | fix(sidebar): a chat's key follows the list it shows in (#2957) |
| `a86704202` | 2026-12-16 | #2957 | sidebar | in scope | todo |  |  | fix(sidebar): sync follows watch frames, waits for prefs, never gives up a read (#2957) |
| `7795057ad` | 2026-12-16 | #2957 | sidebar | in scope | partial | In Rune's model, a chat's folder place is apart from its unpinned place: a trip through a folder (filed, moved or reset there, then filed out or the folder removed) leaves its unpinned place as it was and no folder place; a reset clears only the place the chat lists by; __proto__ is a valid group or folder name (tested). UTF-16 id ties, the midpoint loop (an example test) and React's own-entry lookups: not covered by a property | `a_trip_through_a_folder_keeps_the_chats_unpinned_place`, `a_reset_clears_the_place_the_chat_lists_by`, `a_reserved_word_is_a_valid_name` in `apps/rune/crates/model/src/sidebar_layout/props_tests.rs` | fix(sidebar): own-entry lookups, id-only reserve, folder places apart (#2957) |
| `bd5f78854` | 2026-12-16 | #2957 | rune | in scope | todo |  |  | fix(rune): a missed-frame read waits for a write sent in the same reply (#2957) |
| `7e377c8d4` | 2026-12-16 | #2957 | sidebar | in scope | todo |  |  | fix(sidebar): make the shared layout sync safe under races and reconnects (#2957) |
| `1582c4f48` | 2026-12-16 | #2957 | sidebar | in scope | tested | an op naming `\_\_proto\_\_` changes nothing; parse never keeps that id | `an_op_naming_the_reserved_id_changes_nothing`, `parse_drops_the_reserved_id` in `apps/rune/crates/model/src/sidebar_layout/props_tests.rs` | fix(sidebar): no layout table holds the id \_\_proto\_\_ (#2957) |
| `070a6f012` | 2026-12-16 | #2956 | acp | in scope | todo |  |  | fix(acp): drive Windows agent stdio through tokio so an idle acp-agent thread stays parked (#2956) |
| `f08ebaf40` | 2026-12-16 | #2957 | rune | in scope | todo |  |  | fix(rune): read the sidebar layout from its watch's first frame (#2957) |
| `3c8ee5000` | 2026-12-16 | #2843 | rune | in scope | todo |  |  | fix(rune): toast only after the installed agent config is saved (#2843) |
| `abcb6382a` | 2026-12-16 | #2819 | rune | in scope | tested | a catalog-derived agent config keeps its distribution's env: the installed env, else the host platform binary's unless managed by npm; npx and uvx env; string values only | `a_derived_config_keeps_its_distributions_env` in `apps/rune/crates/model/src/selector/entries_props_tests.rs` | fix(rune): preserve distribution env in catalog-derived agent configs (#2819) |
| `3c188dc73` | 2026-12-15 | #2938 | ws | in scope | todo |  |  | fix(ws): cache the cursor-replay order verdict on Windows too (#2938) |
| `a7a3f7c3b` | 2026-12-15 | #2913 | rune | in scope | todo |  |  | fix(rune): copy a browser's earlier device keys to the host's device id (#2913) |
| `887bed08f` | 2026-12-15 | #2249 | subagents | in scope | partial | Rune counts a sub-agent as running only while its chat's agent is live (P1.2n), and the host-start reconcile ends exactly the open work, its ends close it, and reading past a clean checkpoint ends the same calls (P1.4g) (tested). Each sub-agent session's open tool calls, which its settle and a dead agent's teardown close, follow the last event of each call (P1.4h). The settle and teardown wiring in the manager: P1.4 | `a_dead_agent_runs_no_subagents`, `a_live_agent_runs_exactly_its_unfinished_subagents` in `apps/rune/crates/model/src/acp/session_props_tests.rs`; `exactly_the_open_work_ends`, `the_ends_leave_nothing_open`, `reading_past_a_clean_checkpoint_ends_the_same_calls` in `src-tauri/src/acp/session_persistence/open_work_props_tests.rs`; `open_calls_follow_the_last_event_of_each_call` in `src-tauri/src/acp/session/subagents_props_tests.rs` | fix(subagents): end sub-agent rows and tool calls a dead host or agent left running (#2249) |
| `f89be6e2f` | 2026-12-15 | #2933 | antigravity | needs review | todo |  |  | fix(antigravity): let the browser wait for the full usage check (#2933) |
| `7c03cd4d3` | 2026-12-15 | #2313 | landing | skipped | landing (out of scope) |  |  | fix(landing): list features, pricing, FAQ and compare in llms.txt (#2313) |
| `d83ccf68d` | 2026-12-15 | #2906 | rune | in scope | todo |  |  | fix(rune): editor, viewer, canvas and notes copy and a local Show in File Manager (#2906) |
| `568ce19df` | 2026-12-14 | #2902 | rune | in scope | partial | In Rune's model, a display prompt the host records (display_record_blocks) reads back as typed through the recorded-prompt reverse (wire_blocks_to_display), for typed [Context N] markers with and without escaping backslashes, the selection label and its suffix, quote lines, fences and a skill chip; other blocks pass through the record unchanged (tested). The echo's chips and the wireSkills kept for a Retry: example tests only | `a_recorded_display_prompt_reads_back_as_typed`, `other_blocks_pass_through` in `apps/rune/crates/model/src/acp/wire_display_props_tests.rs` | fix(rune): show the user's text and chips for resumed and echoed prompts (#2902) |
| `d6dd3b8ff` | 2026-12-14 | #2900 | rune | in scope | partial | Rune's held write to an unread settings key, checked against a reference rule: when the read lands, the host's record (the defaults when it has none or it is not an object, the reset's record after a Reset all with its kept fields from the host) takes every field the user changed with its value on the last screen, and loses every field the user removed (tested over random write and reset sequences). The toast, the re-read and the link handling: example tests only; the parked-host part of this merge commit: not covered | `the_held_write_is_the_hosts_record_with_the_users_changes` in `apps/rune/crates/app/src/sync_unread_props_tests.rs` | fix(rune): hold a settings write until its key is read instead of dropping it (#2900) |
| `9ad9445f3` | 2026-12-14 | #2899 | rune | in scope | todo |  |  | fix(rune): links in the Markdown preview and notes ask before opening (#2899) |
| `e16635539` | 2026-12-14 | #2923 | auth | in scope | todo |  |  | fix(auth): the direct desktop skips compat device enrollment (#2923) |
| `586cf6205` | 2026-12-14 | #2898 | rune | in scope | todo |  |  | fix(rune): send attachments as bytes and hide local openers on a remote host (#2898) |
| `8ec77d72b` | 2026-12-14 | #2924 | acp | in scope | partial | Rune reads the same missing npx binary as React's npxDamagedCacheBin (differential against its three regexes: Windows cmd, POSIX shells after exit 127 or in the stderr tail), and the earliest shell line wins (tested; a '.' first Windows match is #3181). The src-tauri recovery: P1.4 | `rune_and_react_read_the_same_missing_binary`, `the_earliest_shell_line_names_the_binary` in `apps/rune/crates/model/src/acp/setup_error_bin_props_tests.rs` | fix(acp): recover when npx cannot find a cached agent executable on any shell (#2924) |
| `93657eff2` | 2026-12-14 | #2919 | connect | in scope | partial | Rune treats the page as the server only when its origin is the base URL's (letter case, explicit default port, path and query don't matter) and not Connect's web app (given, blank or absent, then the default), never for a lookalike (userinfo prefix, sub-domain, suffix, another port or scheme), and the token screen opens a host only on a direct page, signed in, with /health's host id in the fleet (tested against a parts-based oracle). The screen itself: example tests only | `the_page_is_the_server_only_on_its_own_origin`, `a_lookalike_origin_is_not_the_server`, `the_token_screen_opens_a_host_only_when_everything_agrees`, `the_connect_web_app_is_never_the_server` in `apps/rune/crates/app/src/first_run_direct_props_tests.rs` | fix(connect): open a server's own domain straight in, without the Connect lobby (#2919) |
| `3eb0044f3` | 2026-12-14 | #2920 | connect | in scope | todo |  |  | fix(connect): treat inbound frames as liveness during resubscribe (React + Rune) (#2920) |
| `18dee71d7` | 2026-12-14 | #2921 | rune | in scope | todo |  |  | fix(rune): authenticate HTTP and the direct terminal with the enrolled device (#2921) |
| `f51f616cc` | 2026-12-14 | #2915 | ws | in scope | todo |  |  | fix(ws): serve cursor subscribes from the ring or the log tail, not a full log read (#2915) |
| `9f3b535e6` | 2026-12-14 | #2922 | auth | in scope | todo |  |  | fix(auth): attribute web auth refusals and authenticate frontend log posts (#2922) |
| `65a268c74` | 2026-12-14 | #2896 | rune | in scope | todo |  |  | fix(rune): match React's diff pane states and keep the Changes badge seen across restarts (#2896) |
| `0352f8af6` | 2026-12-14 | #2916 | connect | needs review | todo |  |  | fix(connect): a host-served web page reaches its own host over the page origin (#2916) |
| `e9092902e` | 2026-12-14 | #2918 | terminal-ws | in scope | todo |  |  | fix(terminal-ws): send keepalive pings so proxies keep idle terminals open (#2918) |
| `59c442628` | 2026-12-14 | #2895 | rune | in scope | partial | Rune's worktree write block (isGitWriteBlocked) refuses a git write exactly where the path is unresolved for some project (inside its managed worktree folder under no listed worktree) and resolved for none, in any project order, with paths written with a trailing slash, Windows backslashes or letter case, a project whose name starts with another's, and a project inside another's worktree folder (tested against a segment-based oracle). The read-only server gating of Git and GitHub writes: not covered | `a_write_is_blocked_only_where_no_project_resolves_the_path`, `unknown_and_empty_paths_stay_writable`, `a_project_inside_another_projects_worktree_folder_resolves_it` in `apps/rune/crates/model/src/git/write_block_props_tests.rs` | fix(rune): gate Git and GitHub writes on a read-only server and port the worktree write block (#2895) |
| `c86cf17e7` | 2026-12-14 | #2894 | rune | in scope | todo |  |  | fix(rune): send LF for Shift+Enter in the terminal and toast a failed write once (#2894) |
| `d1de4e05e` | 2026-12-13 | #2867 | rune | in scope | partial | Rune's composer tools match React's TERMUL_TOOLS: each of the five tools (Computer Use included) sends React's wire text, its wire text and the legacy termul wording read back as its chip, and a prompt's chips among plain text read back as sent (tested against React's table, printed with Bun). The menu icons and lines: not covered | `each_tool_sends_and_reads_back_as_react_does`, `tool_chips_read_back_as_sent` in `apps/rune/crates/model/src/acp/tool_chips_props_tests.rs` | fix(rune): list Computer Use in Troupe tools, with each tool's icon and line (#2867) |
| `67e59a931` | 2026-12-13 | #2866 | connect | in scope | partial | Rune's oauth_redirect_returns_to allows exactly the GitHub sign-in returns the Connect worker's own isAllowedOAuthRedirect allows, on all 54,000 combinations of schemes, user info, hosts (lookalikes, loopback, IPv6), ports, paths (base-path prefixes, //, backslashes) and app addresses, with and without dev auth (vectors written by the worker's function in Bun), and a web page redirects exactly there while native always polls (tested). The sign-in screens themselves: example tests only | `rune_allows_exactly_the_returns_the_connect_worker_allows`, `a_web_page_redirects_exactly_where_the_worker_returns_and_native_always_polls` in `apps/rune/crates/app/src/settings_troupe_connect_oauth_route_vectors_tests.rs` | fix(connect): web sign-in on self-hosted hosts uses the poll flow (#2866) |
| `dda1e13b3` | 2026-12-13 | #2757 | browser | in scope | todo |  |  | fix(browser): move the annotation crop write off the async runtime (#2757) |
| `e990b278d` | 2026-12-13 | #2641 | terminal | needs Rune check | todo |  |  | fix(terminal): mark terminal disconnected on exit in primary init effect (#2641) |
| `6b416bdb9` | 2026-12-13 | #2854 | rune | needs Rune check | todo |  |  | fix(rune): show the Rune fallback toast on desktop (#2854) |
| `b84985dd1` | 2026-12-13 | #2837 | rune | in scope | todo |  |  | fix(rune): create the macOS tray after NSApplication launches (#2837) |
| `2a6d16306` | 2026-12-13 | #2842 | connect | in scope | partial | Connect fleet sync saves every computer except this one (tested). Host-side Allow full control: P1.5 | `fleet_sync_saves_every_computer_but_this_one` in `apps/rune/crates/model/src/connect_props_tests.rs` | fix(connect): allow full control from the Connect page in both clients, list this PC once, explain pairing under relay-only (#2842) |
| `8166fb1f1` | 2026-12-13 | #2807 | rune | in scope | partial | the document word count keeps a leading prose block, drops map front matter and fenced code, and reads at 200 wpm (tested). Held-save edges and explorer folders: P1.2 | `a_leading_block_of_prose_is_counted`, `map_front_matter_is_not_counted`, `fenced_code_is_not_counted`, `read_time_follows_the_word_count` in `apps/rune/crates/model/src/editor/stats_props_tests.rs` | fix(rune): editor held-save edges, explorer folders and document view parity (#2807) |
| `2448b4cea` | 2026-12-12 | #2808 | rune | in scope | todo |  |  | fix(rune): settings rail arrows, phone drawer swipe, pairing Copied indicator, nightly retries (#2808) |
| `f8cd8edeb` | 2026-12-12 | #2802 | rune | in scope | todo |  |  | fix(rune): git panel discard timing, toast pause, date locale and worktree symlinks (#2802) |
| `5b65c4749` | 2026-12-12 | #2817 | rune | in scope | tested | after a rename no tab names the old path, every pane that showed it shows the new path once, no pane holds a tab twice, and each active tab is in its pane | `a_rename_moves_the_file_in_every_pane_and_leaves_no_duplicates` in `apps/rune/crates/model/src/workspace/tabs_props_tests.rs` | fix(rune): rename the editor tab in every pane holding the file (#2776) (#2817) |
| `44fee5a3a` | 2026-12-12 | #2818 | rune | in scope | todo |  |  | fix(rune): launcher saved picks and selector refusal follow-ups (#2818) |
| `1ed2b1861` | 2026-12-12 | #2803 | rune | in scope | partial | Rune's MCP registry read, over random asks, answers and failures: at most one read in flight, an ask with none in flight reads at once, asks during a read become one read when it answers (a list or a failure), no read without an ask, and no ask left unserved once every read answered (tested). The composer follow-ups and the MCP-skipped toast detail in the same commit: not covered | `every_ask_is_served_by_one_read_at_a_time` in `apps/rune/crates/model/src/acp/mcp_read_props_tests.rs` | fix(rune): composer follow-ups and the MCP-skipped toast detail (#2803) |
| `640b10e9a` | 2026-12-12 | #2827 | rune | in scope | todo |  |  | fix(rune): selection bar's Add to context and Save to Notes take clicks (#2827) |
| `02861b1ee` | 2026-12-12 | #2811 | connect | in scope | todo |  |  | fix(connect): send Connect control-plane requests through the desktop host (#2811) |
| `c1ab0d98d` | 2026-12-12 | #2794 | rune | in scope | todo |  |  | fix(rune): stream the updater archive and time out on stalls, not total time (#2794) |
| `5f70fe034` | 2026-12-12 | #2795 | rune | in scope | todo |  |  | fix(rune): settings select height, palette glyphs and sentence-case copy (#2795) |
| `2dcb3c591` | 2026-12-12 | #2792 | rune | in scope | todo |  |  | fix(rune): profile picker options, note card meta, tool strip badges and agent form paste icon (#2792) |
| `f580a3f69` | 2026-12-12 | #2809 | connect | needs review | todo |  |  | fix(connect): call the platform fetch unbound in the Cloudflare tunnel provider (#2809) |
| `73a6610e5` | 2026-12-12 | #2790 | rune | in scope | todo |  |  | fix(rune): install agents from the composer picker (#2790) |
| `99187c2e1` | 2026-12-12 | #2791 | rune | in scope | partial | the Mermaid view: a press without movement stops it following a new fit, a zoom step is exact (unrounded), and zoom and pan stay finite and bounded (tested). Chat pane focus and the light export: P1.2 | `a_grab_stops_the_view_following_a_new_fit`, `one_step_in_moves_exactly_one_step`, `zoom_stays_in_bounds_and_the_view_stays_finite` in `apps/rune/crates/model/src/diagram_view_props_tests.rs` | fix(rune): chat pane focus, Mermaid light export and per-repo Changes discard hold (#2791) |
| `eb0911903` | 2026-12-12 | #2789 | rune | in scope | todo |  |  | fix(rune): type AltGr characters in the web code editor and terminal (#2789) |
| `88c002154` | 2026-12-12 | #2733 | rune-handoff | in scope | todo |  |  | fix(rune-handoff): let a slow Rune download finish and show its progress (#2733) |
| `996185d19` | 2026-12-12 | #2783 | rune | in scope | todo |  |  | fix(rune): settings, dialogs, markdown and copy polish from #2525 (#2783) |
| `4d0bba43d` | 2026-12-12 | #2784 | rune | in scope | todo |  |  | fix(rune): rail focus reveals, menu label width and phone composer text (#2525) (#2784) |
| `983f776b4` | 2026-12-12 | #2748 | rune | in scope | todo |  |  | fix(rune): close ME4 follow-ups for downloads and chips (#2748) |
| `f8321d4dd` | 2026-12-12 | #2780 | rune | in scope | partial | reopening a project opens exactly its saved folders under the root, in the root's spelling, each listed once, closing others; prefix siblings, the root and folders elsewhere stay closed; saved folders reopen the same set (tested). Canvas disk reload, Alt+comma and media tab restore: P1.2 | `exactly_the_saved_folders_under_the_root_open`, `saved_open_folders_reopen_the_same_folders` in `apps/rune/crates/model/src/explorer/restore_props_tests.rs` | fix(rune): canvas disk reload, Alt+comma settings and media tab restore (#2780) |
| `3b8609859` | 2026-12-12 | #2781 | rune | in scope | todo |  |  | fix(rune): markdown document view mermaid controls, stats and heading sizes (#2781) |
| `eab693c11` | 2026-12-12 | #2772 | rune | in scope | partial | Rune's ports of encodeURIComponent, encodeURI and decodeURIComponent (used by the context token and file links) follow ECMAScript: exactly the unreserved (and for encodeURI the reserved) characters kept, every other UTF-8 byte as upper-case %XX, decoding undoes either encoder, escapes decode in either hex case where JavaScript decodes them and fail where it throws (cut-off, overlong, surrogate, over U+10FFFF, bad escapes; measured with Bun), + stays + (tested). Notification titles, thread notes, sub-agent models and the custom agent dialog: not covered | `encode_uri_component_follows_the_spec`, `encode_uri_follows_the_spec`, `decoding_undoes_encoding`, `escapes_decode_where_javascript_decodes_them`, `a_bad_escape_does_not_decode` in `apps/rune/crates/model/src/composer/uri_props_tests.rs` | fix(rune): notification titles, thread notes, sub-agent models and custom agent dialog (#2699) (#2772) |
| `6e81d5424` | 2026-12-12 | #2768 | rune | in scope | partial | an Overwrite drops the precondition for the next write, and Saved.wrote says whether a write landed (tested). Held saves across projects, discarded and deleted files, toasts in the app crate: P1.2 | `saves_reach_the_disk_one_write_at_a_time` in `apps/rune/crates/model/src/editor/save_props_tests.rs` | fix(rune): editor save follow-ups and held-save edge cases (#2768) |
| `78d5813bb` | 2026-12-12 | #2774 | rune | in scope | todo |  |  | fix(rune): composer focus, narrow composer and phone sheet gaps (#2699) (#2774) |
| `82c3c280d` | 2026-12-12 | #2769 | rune | in scope | todo |  |  | fix(rune): open the Connect fleet from the token screen and save web device keys only after IndexedDB commits (#2769) |
| `226b8e55e` | 2026-12-12 | #2761 | connect | in scope | todo |  |  | fix(connect): recover relay admission after E2EE-only or sign-in changes, and drop revoked device trust on remote HTTP (#2761) |
| `e505040f1` | 2026-12-12 | #2766 | renderer | needs Rune check | todo |  |  | fix(renderer): never overwrite stored refusals after a failed read (#2766) |
| `e80928c49` | 2026-12-11 | #2750 | rune | in scope | todo |  |  | fix(rune): launcher saved picks and selected agent follow-ups (#2750) |
| `74d07e961` | 2026-12-11 | #2752 | rune | in scope | todo |  |  | fix(rune): close remaining git parity gaps from #2697 (#2752) |
| `5ad61ebb4` | 2026-12-11 | #2753 | rune | in scope | todo |  |  | fix(rune): worktree reconciler, terminal clear marks, phone snapshot rename focus (#2700) (#2753) |
| `c1d3c2b87` | 2026-12-11 | #2743 | rune | in scope | todo |  |  | fix(rune): discarding during a rename never writes the held save (#2743) |
| `688173d9c` | 2026-12-11 | #2745 | rune | in scope | todo |  |  | fix(rune): reload selector refusals on agent change and never overwrite them after a failed read (#2745) |
| `40f3feb74` | 2026-12-11 | #2759 | connect | needs Rune check | todo |  |  | fix(connect): recover failed cross-project launches in place, stop retry loops, and bound sign-out (#2759) |
| `283f52f4d` | 2026-12-11 | #2746 | rune | in scope | todo |  |  | fix(rune): disable Chat Changes' Discard all while a git write runs (#2746) |
| `75b9b6dc9` | 2026-12-11 | #2744 | rune | in scope | tested | every enabled registry MCP server is either sent to the agent or named as skipped, never both, in order; disabled ones go nowhere; stdio always goes; HTTP and SSE go while capabilities are pending or when advertised | `every_enabled_server_is_sent_or_named_as_skipped` in `apps/rune/crates/model/src/acp/create_props_tests.rs` | fix(rune): warn when a launched chat skips MCP servers (#2744) |
| `d4ef3b491` | 2026-12-11 | #2726 | rune | in scope | partial | the model's save machine: one write in flight, a save asked for during a write is never lost, preconditions match the disk (tested). The rename hold and project-switch flush in the app crate: P1.2 | `saves_reach_the_disk_one_write_at_a_time` in `apps/rune/crates/model/src/editor/save_props_tests.rs` | fix(rune): editor saves survive renames and queued saves keep their toasts (#2726) |
| `03f6c5f58` | 2026-12-11 | #2737 | rune | in scope | todo |  |  | fix(rune): wrap long field title in question-batch stepper (#2737) |
| `a2d5b224d` | 2026-12-11 | #2725 | rune | in scope | todo |  |  | fix(rune): selected agent follows React on removal, folderless projects and moved chats (#2725) |
| `072556c24` | 2026-12-11 | #2724 | rune | in scope | todo |  |  | fix(rune): phone Recents targets the open tab and live title; menus close with their chat (#2724) |
| `4862955d0` | 2026-12-11 | #2331 | rune | in scope | tested | the launcher's own model and mode picks win; without one, the saved model and mode apply exactly when the session lists them | `a_launched_chat_starts_on_the_pick_the_launcher_shows` in `apps/rune/crates/model/src/acp/launcher_options_props_tests.rs` | fix(rune): a launched chat keeps the model the launcher shows (#2331) |
| `7aa6932ee` | 2026-12-11 | #2721 | rune | in scope | todo |  |  | fix(rune): composer selector hides refused values, animates Edit controls, names flyout groups (#2721) |
| `cf031f4af` | 2026-12-11 | #2332 | rune | in scope | partial | a new chat starts with the enabled registry servers its agent can take (tested by P1.2i). Recording the launch's servers on the session: P1.2 | `every_enabled_server_is_sent_or_named_as_skipped` in `apps/rune/crates/model/src/acp/create_props_tests.rs` | fix(rune): start new chats with the enabled MCP registry servers (#2332) |
| `ac2db4f64` | 2026-12-11 | #2723 | rune | in scope | todo |  |  | fix(rune): no git reads during writes, fresh worktree branch after checkout (#2723) |
| `e9295ef72` | 2026-12-11 | #2647 | rune | in scope | todo |  |  | fix(rune): wrap a long field title in the agent request card (#2647) |
| `b7d921ac2` | 2026-12-11 | #2716 | remote | in scope | todo |  |  | fix(remote): follow-ups from the v1a review (#2716) |
| `d81e8d86c` | 2026-12-11 | #2704 | rune | in scope | partial | a switched conversation folds into rail rows that hold every session exactly once, each row a real continuedFrom chain in listed order; a plain chain is one row; a self-link or a link to no listed session is no link (tested). Folded rows' titles and scroll on send: P1.2 | `every_session_is_in_exactly_one_row`, `a_plain_chain_is_one_row`, `a_link_to_itself_or_to_no_listed_session_is_no_link` in `apps/rune/crates/model/src/acp/chain_props_tests.rs` | fix(rune): one rail row after an agent switch and full chat references (#2704) |
| `c4f2590f7` | 2026-12-11 | #2713 | rune | in scope | partial | the offline reader reads every block and skips handoff markers (tested). Durable rename and archive, push cache: P1.3 | `offline_transcripts_read_every_block_and_skip_handoff_markers` in `apps/rune/crates/model/src/remote_cache_props_tests.rs` | fix(rune): remote access follow-ups for offline chats, host removal and push cache (#2713) |
| `ffd61bcc2` | 2026-12-11 | #2702 | rune | in scope | todo |  |  | fix(rune): git unstage-all race, stash actions, and worktree-aware changes panel (#2702) |
| `5983995f3` | 2026-12-11 | #2705 | rune | in scope | todo |  |  | fix(rune): terminal Ctrl+V, phone key bar paste and focus, and the terminal limit message (#2705) |
| `f05acdf40` | 2026-12-11 | #2706 | rune | in scope | todo |  |  | fix(rune): editor auto save and Overwrite/Reload after a refused save (#2706) |
| `e9908f2b1` | 2026-12-11 | #2701 | rune | in scope | todo |  |  | fix(rune): remember the selected agent so terminal AI help and Generate message work (#2701) |
| `62b68f8e3` | 2026-12-10 | #2708 | rune | in scope | todo |  |  | fix(rune): lift the desktop socket's 16 MiB frame limit (#2708) |
| `bcdd5c47f` | 2026-12-10 | #2690 | rune | in scope | todo |  |  | fix(rune): selection bar acts on a chat outside the active pane (#2690) |
| `a02c277d8` | 2026-12-10 | #2689 | rune | in scope | todo |  |  | fix(rune): keep tool-call rows inside the chat column (#2689) |
| `72fbde1db` | 2026-12-10 | #2688 | rune | in scope | todo |  |  | fix(rune): take the first chat index row for a live agent that names a config (#2688) |
| `d44d0d036` | 2026-12-10 | #2687 | rune | in scope | todo |  |  | fix(rune): centre the line in every single-line text field (#2687) |
| `a04bd4d8b` | 2026-12-10 | #2685 | rune | in scope | todo |  |  | fix(rune): stop linking a lone "/" in prose and show the agent's icon on native subagents (#2685) |
| `c88ee5919` | 2026-12-10 | #2686 | rune | in scope | todo |  |  | fix(rune): clear the macOS traffic lights in the rail header and draw the rail divider (#2686) |
| `22cf7dbb3` | 2026-12-10 | #2684 | nightly | needs review | todo |  |  | fix(nightly): rerun unknown failures on --lib only, record the macOS pty job test (#2684) |
| `eb7c6054e` | 2026-12-10 | #2682 | rune | in scope | todo |  |  | fix(rune): drop the duplicate new-terminal focus from two overlapping merges (#2682) |
| `b19af35d4` | 2026-12-10 | #2681 | nightly | in scope | todo |  |  | fix(nightly): stop the build keychain auto-locking and the host MCP thread leak (#2681) |
| `e5075b67d` | 2026-12-10 | #2656 | rune | in scope | todo |  |  | fix(rune): keep a multi-line command's tool row one line tall (#2656) |
| `192abda03` | 2026-12-10 | #2652 | rune | in scope | todo |  |  | fix(rune): a new terminal takes the keyboard, as React's does (#2652) |
| `dc5c39483` | 2026-12-10 | #2630 | rune | in scope | tested | the pairing countdown follows the code's age alone, even while a New code request is in flight | `the_pairing_countdown_ignores_an_in_flight_new_code` in `apps/rune/crates/model/src/device_trust_props_tests.rs` | fix(rune): single-use pairing on the desktop tunnel card and pairing panel follow-ups (#2630) |
| `870255017` | 2026-12-10 | #2659 | rune | in scope | todo |  |  | fix(rune): show the composer effort picker as a flyout like the classic app (#2659) |
| `1890ba255` | 2026-12-10 | #2676 | rune | in scope | todo |  |  | fix(rune): zoom keys in a focused text field zoom the ui, not the browser page (#2676) |
| `f87001e28` | 2026-12-09 | #2674 | rune | in scope | todo |  |  | fix(rune): keep a toast reachable over the open phone drawer (#2674) |
| `5dadfd292` | 2026-12-09 | #2673 | rune | in scope | todo |  |  | fix(rune): scope device keys to the id the host gave a signed device (#2673) |
| `527a6b717` | 2026-12-09 | #2670 | rune | in scope | todo |  |  | fix(rune): open the phone drawer without focusing its chat search (#2670) |
| `f19ff59df` | 2026-12-09 | #2664 | - | in scope | partial | wire: a plain delete keeps the old shape; a delete from an older client is plain (tested). Host keeps a non-empty chat: P1.5 | `crates/troupe-protocol/src/ws/compat_tests.rs` | fix: discard an empty new chat only if it is still empty (#2664) |
| `1ca994dd0` | 2026-12-09 | #2666 | rune | in scope | todo |  |  | fix(rune): keep chat pictures within a memory budget (#2666) |
| `5d9c10144` | 2026-12-09 | #2669 | rune | in scope | todo |  |  | fix(rune): show the server time limits as read-only on the phone (#2669) |
| `2d7fa0314` | 2026-12-09 | #2654 | rune | in scope | todo |  |  | fix(rune): launch failure toasts match React; Check for Updates only with an updater (#2654) |
| `19b366c44` | 2026-12-09 | #2653 | chat | needs review | todo |  |  | fix(chat): format tool JSON results only once a card opens; null-safe result reads (#2653) |
| `3ff218876` | 2026-12-09 | #2660 | rune | in scope | todo |  |  | fix(rune): consent card host follow-ups (#2660) |
| `cd106cce4` | 2026-12-09 | #2657 | rune | in scope | todo |  |  | fix(rune): a new terminal takes keyboard focus (#2657) |
| `73c507792` | 2026-12-09 | #2649 | rune | in scope | todo |  |  | fix(rune): draw the canvas editor on Rune's Metal backend (#2644) (#2649) |
| `eaecbc68f` | 2026-12-09 | #2650 | rune-handoff | in scope | todo |  |  | fix(rune-handoff): wait for a crashed Rune's server to free the data dir (#2645) (#2650) |
| `2829f1899` | 2026-12-09 | #2640 | rune | in scope | todo |  |  | fix(rune): land composer file drops on the composer under the pointer (#2640) |
| `6ef8abc00` | 2026-12-09 | #2623 | rune | in scope | todo |  |  | fix(rune): palette band, settings filter and history filter show focus and centre like React (#2623) |
| `87c6e6035` | 2026-12-09 | #2637 | rune | in scope | todo |  |  | fix(rune): show streamed chat words on the arrival frame (#2637) |
| `d51c61330` | 2026-12-09 | #2607 | rune | in scope | todo |  |  | fix(rune): retry Create automation and replay consent tickets (#2607) |
| `3eedec470` | 2026-12-09 | #2635 | parity | needs review | todo |  |  | fix(parity): expose Rune labels the way React's accessibility tree does (#2635) |
| `59c4e82ce` | 2026-12-09 | #2584 | rune | in scope | partial | a project-prefs write keeps every plain env var, never stores a secret raw, and sends only newly typed secrets to the keychain (tested). The keychain write order on the app side: P1.3 | `a_prefs_write_keeps_plain_vars_and_never_stores_a_secret` in `apps/rune/crates/model/src/prefs_props_tests.rs` | fix(rune): keep project env vars on a project-prefs write (#2584) |
| `42b8fc949` | 2026-12-09 | #2617 | rune | in scope | todo |  |  | fix(rune): keep a symlinked client file during parallel tests (#2617) |
| `48f144e93` | 2026-12-09 | #2615 | rune | in scope | todo |  |  | fix(rune): restore pending questions and elicitations (#2615) |
| `ee4d59dd5` | 2026-12-09 | #2616 | rune | in scope | todo |  |  | fix(rune): pass the resolved shell into a new terminal (#2616) |
| `1cfd42cc5` | 2026-12-09 | #2595 | parity,rune | in scope | todo |  |  | fix(parity,rune): integrated shell for the parity server; linear terminal path scan (#2595) |
| `1590a174d` | 2026-12-09 | #2593 | rune | in scope | todo |  |  | fix(rune): fields of their own height centre their line (#2593) |
| `8a2d1efc7` | 2026-12-09 | #2559 | rune | in scope | todo |  |  | fix(rune): resume draft saving after chat remount and capture paste target composer (#2559) |
| `e9f08ca79` | 2026-12-09 | #2585 | workspace | in scope | todo |  |  | fix(workspace): close duplicate editor tab in its own pane across React and Rune (#2585) |
| `efa21f6b4` | 2026-12-09 | #2610 | rune | in scope | todo |  |  | fix(rune): apply terminal settings to the live terminal (#2610) |
| `6fc3f3f09` | 2026-12-09 |  | rune | in scope | todo |  |  | fix(rune): check for updates again on the classic interval |
| `447e0b6e6` | 2026-12-09 |  | rune | in scope | todo |  |  | fix(rune): mint pairing codes on the About connect card |
| `c7c1a2348` | 2026-12-09 |  | rune | in scope | todo |  |  | fix(rune): free closed transcripts and wire auth and browser effects |
| `af7ed3e88` | 2026-12-09 | #2604 | rune | in scope | todo |  |  | fix(rune): keep an empty chat's on-screen options when it starts again (#2604) |
| `366340c55` | 2026-12-09 | #2598 | rune | in scope | todo |  |  | fix(rune): grant host-local auth on signed device sign-in (#2598) |
| `c27dd8dc6` | 2026-12-09 | #2608 | rune | in scope | todo |  |  | fix(rune): move the caret by visual line before prompt history (#2608) |
| `8261d4181` | 2026-12-09 |  | rune | in scope | todo |  |  | fix(rune): flex-wrap rows that called row().wrap() |
| `5cfb9ae53` | 2026-12-09 | #2569 | rune | in scope | todo |  |  | fix(rune): end prompt-history browse when a pill is inserted (#2569) |
| `e0998d224` | 2026-12-09 |  | rune | in scope | todo |  |  | fix(rune): install /ws snapshot events and reconcile lost prompts |
| `277582675` | 2026-12-08 | #2565 | rune | in scope | todo |  |  | fix(rune): close a table Download menu when its row or chat leaves (#2565) |
| `34db2ead4` | 2026-12-08 |  | rune | in scope | todo |  |  | fix(rune): send a platform name from the web client |
| `f8e3d6bbd` | 2026-12-08 | #2552 | rune | in scope | partial | timestamp parse and link/path parsing never panic on any text, and found path ranges fall on character boundaries (tested). The quoted code-only reply excerpt in rendered.rs: P1.2 | `the_timestamp_parse_never_panics` in `apps/rune/crates/model/src/settings/account_chip_props_tests.rs`, `link_parsing_never_panics_and_ranges_fall_on_characters` in `apps/rune/crates/ui/src/markdown/links_props_tests.rs` | fix(rune): no panic on non-ASCII links, paths and timestamps; quoted code-only reply saves as code (#2552) |
| `e28c37e93` | 2026-12-08 | #2545 | rune | in scope | todo |  |  | fix(rune): ui polish 2 — panel fields centre their line, chevrons turn only their glyph (#2545) |
| `8b9d91d26` | 2026-12-08 | #2526 | rune | in scope | todo |  |  | fix(rune): ui polish — field focus edge, launcher wrap at 320 px, new tab menu width, collapsed rail (#2526) |
| `bdf5365d6` | 2026-12-08 | #2540 | rune | in scope | todo |  |  | fix(rune): keep the web canvas painting while sub-agents run (#2540) |
| `d1c3594bc` | 2026-12-08 | #2506 | remote | in scope | partial | effective_peer reads a loopback peer that carries any proxy header (in any letter case, among unrelated headers) as unspecified on the same port and leaves every other peer alone, and the write predicate then decides it as remote: shared-live deny, administrator policy unless a local peer proved the host-local credential, then local or the remote opt-in, over IPv4 and IPv6 peers, flags, policies and proofs (tested in a harness of the production code and in CI). The router and socket-upgrade wiring, the pairing cap and legacy enrollment: example tests only | `a_forwarded_loopback_peer_is_decided_as_remote` in `src-tauri/src/web/capabilities/peer_props_tests.rs` | fix(remote): tunnelled browsers count as remote for writes and device enrollment (#2506) |
| `1bf45d86b` | 2026-12-08 | #2510 | acp | in scope | partial | Rune recognises a damaged npx cache entry exactly when React's NPX_ENTRY_MANIFEST_PATTERN does (differential, on npm error text and its boundaries; U+0085 and U+FEFF are #3173) (tested). The self-heal itself in src-tauri npx_selfheal.rs: P1.4 | `rune_and_react_agree_on_any_message`, `rune_and_react_agree_on_the_npm_error` in `apps/rune/crates/model/src/acp/setup_error_props_tests.rs` | fix(acp): self-heal damaged npx cache entries once on spawn failure (#2510) |
| `ff2974c0c` | 2026-12-07 | #2507 | acp | in scope | todo |  |  | fix(acp): retry prompts on transient Claude Code OAuth refresh lock contention (#2507) |
| `a6ffdd7ed` | 2026-12-07 | #2512 | ui | in scope | todo |  |  | fix(ui): wrap long elicitation prompt options in React and Rune (#2512) |
| `874ce9ca8` | 2026-12-07 | #2491 | macos | needs review | todo |  |  | fix(macos): require macOS 13.3 (Ventura) in bundle and Homebrew cask (#2491) |
| `1ab97e542` | 2026-12-07 | #2513 | accounts | in scope | partial | Making another Claude account the default in Rune renews the credentials of exactly the projects React restarts (none without a snapshot or when the default does not change; else every project without its own account), over random defaults, targets and project overrides (tested against React's setDefaultAccount). Whether the renewal comes before the host write: not covered by any test. The restart after the write, Codex and Antigravity, and the React dialogs: example tests only | `a_new_default_reaches_exactly_the_projects_that_follow_it` in `apps/rune/crates/app/src/settings_accounts_props_tests.rs` | fix(accounts): propagate default account changes to follower project chats (#2513) |
| `e7ddce56c` | 2026-12-07 | #2494 | ssh | needs Rune check | todo |  |  | fix(ssh): leave SSH workspace on remaining React chat and tab openers (#2494) |
| `72ab5a2d0` | 2026-12-07 | #2508 | acp | in scope | todo |  |  | fix(acp): recover session reopen cwd after worktree relocation (#2508) |
| `17e1fa6fc` | 2026-12-07 | #2492 | updater | needs Rune check | todo |  |  | fix(updater): prevent oversized update-ready toast height when mounted hidden (#2492) |
| `b932dd9f1` | 2026-12-07 | #2496 | rune | in scope | todo |  |  | fix(rune): no console window and the Troupe icon for troupe-rune on Windows and macOS (#2496) |
| `9ca183ebd` | 2026-12-07 | #2489 | desktop | in scope | todo |  |  | fix(desktop): rename a macOS bundle still named "Termul Manager.app" to Troupe.app (#2489) |
| `cf95cad85` | 2026-12-07 | #2481 | mcp | in scope | partial | wire: `permission_resolved` maps to exactly one event (tested). Live clear of answered approvals: P1.4 | `crates/troupe-protocol/src/wire_names_tests.rs` | fix(mcp): clear MCP-answered approvals live and polish Troupe MCP settings (M1, L1, L2) (#2481) |
| `46c7f613f` | 2026-12-07 | #2407 | desktop | in scope | todo |  |  | fix(desktop): auto-disable the WebKitGTK DMABUF renderer on NVIDIA + Wayland (#2407) |
| `031673a8f` | 2026-12-07 | #2405 | rail | needs review | todo |  |  | fix(rail): leave the SSH workspace before opening project tabs (#2403) (#2405) |
| `0b733140f` | 2026-12-05 | #2442 | rune | in scope | todo |  |  | fix(rune): animate chat updates the agent host brings (#2442) |
| `0f9306db5` | 2026-12-05 | #2361 | rune | in scope | todo |  |  | fix(rune): respawn a restored terminal tab whose PTY the host no longer runs (#2361) |
| `7d0c3c8d9` | 2026-12-05 | #2371 | rune | in scope | todo |  |  | fix(rune): focus the remaining terminal after a terminal tab closes (#2371) |
| `833c3679a` | 2026-12-05 | #2362 | rune | in scope | todo |  |  | fix(rune): keep the native launch config so the host-local credential reaches ssh\_available (#2362) |
| `d97c8030e` | 2026-12-05 | #2368 | rune | in scope | todo |  |  | fix(rune): wrap long MCP error text inside the error box (#2368) |
| `dfdf2c72a` | 2026-12-05 | #2430 | rune | in scope | todo |  |  | fix(rune): reveal project actions hidden by SSH workspace (#2430) |
| `bb7180869` | 2026-12-05 | #2428 | rune | in scope | todo |  |  | fix(rune): leave SSH workspace for rail project actions (#2428) |
| `a0908bacc` | 2026-12-04 | #2427 | pty | in scope | todo |  |  | fix(pty): hang up a shell's leftover jobs when it exits on its own (#2427) |
| `83a57c263` | 2026-12-04 | #2394 | rune | needs review | todo |  |  | fix(rune): keep Rune web on the CPU canvas when WebGPU is a software adapter (#2394) |
| `c3fee90d8` | 2026-12-04 | #2393 | rune | in scope | todo |  |  | fix(rune): switch back starts the classic AppImage, not its mounted exe (#2393) |
| `da6a5bac5` | 2026-12-04 | #2391 | rune | in scope | todo |  |  | fix(rune): align settings affordances with classic (#2391) |
| `90cce0ba9` | 2026-12-03 | #2330 | github | needs Rune check | todo |  |  | fix(github): keep agent hand-offs on the PR head; readable branches, Ask draft, live chat state (#2330) |
| `3ff9fe913` | 2026-12-03 | #2328 | ui | needs Rune check | todo |  |  | fix(ui): space menu row icons from labels with a shared gap (#2328) |
| `28eb7e612` | 2026-12-03 | #2333 | rune | in scope | todo |  |  | fix(rune): show the mode chip in the new-chat composer (#2333) |
| `65363aae2` | 2026-12-03 | #2325 | workspace | needs Rune check | todo |  |  | fix(workspace): pane content no longer shifts up above an empty band (#2325) |
| `97b1c6b0b` | 2026-12-03 | #2217 | acp | in scope | todo |  |  | fix(acp): start Antigravity on Windows and show its sign-in link (#2217) |
| `cc2755179` | 2026-12-03 | #2320 | rune | in scope | todo |  |  | fix(rune): launch\_from claims the launcher's warm session (#2320) |
| `f32bb3652` | 2026-12-03 | #2311 | browser | in scope | todo |  |  | fix(browser): live address bar on SPA navigation, Copy-first annotate toolbar, copyable rulers (#2311) |
| `1d18e1aaa` | 2026-12-03 | #2319 | rune | in scope | todo |  |  | fix(rune): turn the composer border beam (#2319) |
| `29a5efb2b` | 2026-12-03 | #2318 | server | in scope | partial | Loading projects.json with real folders, missing paths, files and empty paths, archived or not, schema 1 to 4: Lenient keeps every root as stored, Strict fails on the first root that is not an existing folder (naming it) and otherwise canonicalizes every root in order, the default project survives only for a loaded unarchived root with a path, a lenient registry saved and reloaded is unchanged, and a newer schema (even reshaped) is refused without a corrupt backup (tested in a harness of the production code and in CI). LaunchFlags::project_roots choosing Lenient for --desktop: example test only | `strict_and_lenient_loads_follow_the_roots`, `a_newer_schema_is_refused_and_not_backed_up` in `src-tauri/src/acp/project_registry/props_tests.rs` | fix(server): a desktop server starts when a project folder was deleted (#2318) |
| `179cdbcc3` | 2026-12-02 | #2269 | github | in scope | todo |  |  | fix(github): resolve gh CLI from refreshed PATH and fallback directories (#2269) |
| `46d0ad057` | 2026-12-02 | #2304 | rune | in scope | todo |  |  | fix(rune): launcher composer shows the agent's effort and other options (#2304) |
| `c957f94c9` | 2026-12-02 | #2308 | rune | skipped | no files |  |  | fix(rune): give the tab-scroll test's Slots the caption field (#2308) |
| `bf5a374c1` | 2026-12-02 | #2302 | rune | in scope | todo |  |  | fix(rune): open the MCP server menu from the composer's Connectors button (#2302) |
| `56bc8fe71` | 2026-12-02 | #2303 | rune | in scope | todo |  |  | fix(rune): send InstallAcpAgent and browser consent as ledgered commands (#2303) |
| `93f932763` | 2026-12-02 | #2307 | rune | in scope | todo |  |  | fix(rune): scroll the workspace tab strip with a vertical wheel (#2307) |
| `5d3c2bc59` | 2026-12-02 | #2291 | rune | in scope | partial | merging Rune's terminal changes into the shared layout keeps every entry React wrote in order (and its scrollback), drops only terminals Rune closed, writes only fields Rune changed, and never duplicates an id (tested). Worktree commits, the phone Git sheet and launch feedback: P1.2 | `entries_react_wrote_survive_in_order`, `only_the_fields_rune_changed_are_written` in `apps/rune/crates/model/src/persistence/terminal_layout_props_tests.rs` | fix(rune): follow-ups D (R15) — terminal names, worktree commits, phone Git sheet folder, working-copy terminals (#2291) |
| `fd01450c4` | 2026-12-02 | #2297 | rune | in scope | todo |  |  | fix(rune): pin the chat status rail at the top right and open its panels to the left (#2297) |
| `32fe809f5` | 2026-12-02 | #2294 | mobile | needs Rune check | todo |  |  | fix(mobile): pin subagent sheet with inset-0 to prevent top cutoff and improve touch ergonomics (#2294) |
| `e985e0f46` | 2026-12-01 | #2279 | rune | in scope | partial | Rune's older-message paging, over random scroll-ups, whole-payload answers and streamed rows: a scroll-up reads only with no read in flight and the head not known to be the oldest, an answer prepends the asked-for rows before the head or, with none left, marks the head as the oldest, and once the host's first row is the head no scroll-up reads again, streamed rows or not (tested). Spliced bands, seq anchoring, trims, and the lifecycle, notification and new-project fixes in the same commit: not covered | `scrolling_up_reads_until_the_oldest_row_and_then_stops` in `apps/rune/crates/model/src/acp/older_props_tests.rs` | fix(rune): follow-ups C (R15) — lifecycle, paging, notification and new-project review nits (#2279) |
| `f152fe8b7` | 2026-12-01 | #2268 | rune | in scope | partial | Rune's Compact request, over random presses (in states the button allows) and ticks with changing chat signals: a press while pending sends nothing, a disconnect clears it, it gives up within 60 s unless compaction shows running, it completes once a changed tick shows the turn ended after activity and only then, it fails only on a timeout or on signals that changed after the press, and an error clears on the next usage report (tested). The model sheet counts and the launch and sub-agent prepare fixes in the same commit: not covered | `the_request_follows_its_rules_after_every_step`, `a_failure_clears_on_the_next_usage_report` in `apps/rune/crates/model/src/compact_props_tests.rs` | fix(rune): model sheet Compact and counts, launch and sub-agent prepare fixes, scoped vector locale pin (#2268) |
| `fdf372f49` | 2026-12-01 | #2260 | server | in scope | todo |  |  | fix(server): bound the chat tail read instead of parsing the whole tool log (#2251) (#2260) |
| `ce663101c` | 2026-12-01 | #2255 | rune | in scope | todo |  |  | fix(rune): picker agent logos and loading a never-run agent's model list (#2255) |
| `b09448e19` | 2026-12-01 | #2215 | release | needs review | todo |  |  | fix(release): pick Troupe download names, correct the AUR command, align the README tagline (#2215) |
| `63fc64aab` | 2026-12-01 | #2258 | chat | needs Rune check | todo |  |  | fix(chat): harden canvas mentions found in the #1979 review (#2258) |
| `f332dbc8e` | 2026-12-01 | #2259 | launcher | needs Rune check | todo |  |  | fix(launcher): drop the previous project's prompt on a project switch (#2259) |
| `e84fe7635` | 2026-11-30 | #2257 | mobile | needs review | todo |  |  | fix(mobile): pin full-viewport web shells with fixed inset-0 to prevent bottom cutoff (#2257) |
| `d1f712ced` | 2026-11-30 | #2252 | server | in scope | todo |  |  | fix(server): return freed heap to the OS after large history reads (#2251) (#2252) |
| `ae169f4c0` | 2026-11-30 | #2171 | windows | in scope | todo |  |  | fix(windows): unlink account junctions before uninstall deletes app data (#2171) |
| `78ae89106` | 2026-11-30 | #2239 | rune | in scope | todo |  |  | fix(rune): keep account sign-in prompts retryable (#2239) |
| `40de049a3` | 2026-11-29 | #2235 | rune | in scope | todo |  |  | fix(rune): close item overlays with their tab, count overlay entries per session (#2235) |
| `9a106852c` | 2026-11-29 | #2232 | rune | in scope | todo |  |  | fix(rune): page dialogs reach the browser pane end to end (#2232) |
| `80085f1f2` | 2026-11-29 | #2233 | rune | in scope | todo |  |  | fix(rune): match hunk paths with spaces (#2233) |
| `18e99c1d7` | 2026-11-29 | #2219 | rune | in scope | todo |  |  | fix(rune): new chat opens the agent launcher everywhere, and the + menu opens new tabs (#2219) |
| `e1cf94bc8` | 2026-11-29 | #2224 | acp | in scope | todo |  |  | fix(acp): keep a parent agent alive while its orchestrated sub-agents run (#2224) |
| `6f6d71cd0` | 2026-11-29 | #2220 | landing | skipped | landing (out of scope) |  |  | fix(landing): no OS flash on download button, OS-aware subline (#2220) |
| `6914bf77a` | 2026-11-29 | #2207 | subagents | in scope | todo |  |  | fix(subagents): list the composer's agents as sub-agents (#2207) |
| `ff10afd85` | 2026-11-29 | #2208 | rune | in scope | tested | a missing title reads as "Untitled Chat", so valid rows survive beside it | `every_chat_in_the_list_reads_whatever_its_title` in `apps/rune/crates/model/src/chats_props_tests.rs` | fix(rune): preserve valid chats beside malformed persisted rows (#2208) |
| `72ad09df5` | 2026-11-28 | #2147 | projects | in scope | tested | Volume GUID roots and names a plain path would read differently keep their verbatim spelling | `a_volume_guid_root_is_kept`, `a_verbatim_path_without_a_plain_twin_is_kept` in `src-tauri/src/path_validation/props_tests.rs` | fix(projects): keep Volume GUID and trailing dot/space roots verbatim (#2147) |
| `099b2658d` | 2026-11-28 | #2144 | server | in scope | todo |  |  | fix(server): point qr localhost hint at Settings → About and list openapi in --help (#2144) |
| `5911a9c4e` | 2026-11-28 | #2193 | acp | in scope | todo |  |  | fix(acp): let host MCP tools run in agent-initiated turns (#2193) |
| `139eb3ec7` | 2026-11-27 | #2185 | rune | in scope | tested | every chat row reads whatever its title; a null title reads as "Untitled Chat" | `every_chat_in_the_list_reads_whatever_its_title` in `apps/rune/crates/model/src/chats_props_tests.rs` | fix(rune): list every chat when one has no title yet (#2185) |
| `32f83b1a5` | 2026-11-27 | #2170 | browser | in scope | todo |  |  | fix(browser): fix annotation QA bugs, PR #2145 review findings, and nightly skip logic (#2170) |
| `2a268b544` | 2026-11-27 | #2165 | chat | needs Rune check | todo |  |  | fix(chat): let scroll anchoring follow the stream instead of forcing scroll (#2165) |
| `8c8a8d82c` | 2026-11-26 | #2145 | browser | in scope | todo |  |  | fix(browser): fix dropdown black screen, annotation save, ruler UX, hide toggle, and clipboard screenshots (#2145) |
| `277f23dcb` | 2026-11-26 | #2146 | project-registry | in scope | partial | project roots are stored in their plain spelling when one names the same folder (tested). Lenient registry load of old roots: P1.4 | `a_verbatim_path_with_a_plain_twin_is_rewritten` in `src-tauri/src/path_validation/props_tests.rs` | fix(project-registry): store project roots without the \\\\?\\ prefix so Antigravity can list models (#2146) |
| `5db51c17e` | 2026-11-26 | #2133 | renderer | in scope | tested | Rune normalize_path keeps a relative path relative and an absolute one absolute, and is idempotent. Counterexample found: a relative path resolving to its own folder becomes / in both clients (#3051) | `normalizing_keeps_a_path_relative_or_absolute`, `normalizing_is_idempotent` in `apps/rune/crates/model/src/workspace/ids_props_tests.rs` | fix(renderer): keep relative paths relative in normalizePath (#2133) |
| `ac041b50a` | 2026-11-26 | #2121 | mcp | in scope | todo |  |  | fix(mcp): fix desktop, web, and chat-install MCP OAuth flows (#2121) |
| `4bb1b6c9d` | 2026-11-26 | #2131 | web | in scope | tested | For any body length (empty, around one to three chunk sizes, anywhere below four), the /fs/raw body streams exactly its bytes in full chunks with a non-empty last one, every poll after the end answers None instead of panicking, and the read slot is freed once the last chunk is out or as soon as the body is dropped part-way (tested in a harness of the production code and in CI) | `the_body_streams_its_bytes_then_stays_ended`, `a_body_dropped_part_way_frees_its_slot` in `src-tauri/src/web/fs_api/media_raw_body_props_tests.rs` | fix(web): fuse the /fs/raw body stream so a poll after the last chunk cannot panic (#2131) |
| `8f3e5325c` | 2026-11-25 | #2117 | landing | skipped | landing (out of scope) |  |  | fix(landing): keep the tab icon visible and serve favicon.ico (#2117) |
| `51c91afd0` | 2026-11-25 | #2010 | pty | in scope | partial | `value_references_var` reports a variable exactly when expansion substitutes it (tested). Refreshing PATH on the spawn path in `resolve.rs`: P1.4 | `a_reference_is_reported_exactly_when_expansion_substitutes_it` in `src-tauri/src/pty/env_expand/props_tests.rs` | fix(pty): expand $VAR references in project env against the process env (#2010) |
| `1ff16c8fe` | 2026-11-25 | #2105 | rune | in scope | todo |  |  | fix(rune): time-limit cancel-then-switch and close the R6f review lows (R6f follow-up) (#2105) |
| `c3dd37f95` | 2026-11-25 | #2078 | antigravity | in scope | todo |  |  | fix(antigravity): stop reading quota through Google's Cloud Code API (#2078) |
| `3ec4c4801` | 2026-11-24 | #2055 | acp | in scope | todo |  |  | fix(acp): install Google Antigravity on Linux by raising the archive download cap (#2055) |
| `afd89301e` | 2026-11-24 | #2050 | antigravity-accounts | needs review | todo |  |  | fix(antigravity-accounts): gate the unix-only BRAIN test constant so Windows clippy passes (#2050) |
| `7713a20ee` | 2026-11-24 | #2040 | rune | in scope | partial | an agent error counts as a plan limit only for its own agent (an Antigravity chat only Antigravity's quota_exhausted, any other chat never an Antigravity error), and the rejected rate limit resets in whole seconds only for an Antigravity limit with a positive resetsAt (tested). Re-recording the vectors: not a behavior | `a_plan_limit_counts_only_for_its_own_agent`, `a_rejected_rate_limit_resets_when_the_antigravity_limit_does` in `apps/rune/crates/model/src/acp/agents_props_tests.rs` | fix(rune): re-record the acp vectors after #2032 and port the Antigravity plan limit (R6a-4) (#2040) |
| `80b2cc683` | 2026-11-24 | #1984 | mcp | in scope | todo |  |  | fix(mcp): give automation\_apply\_ops ops items a typed schema (#1984) |
| `9bc4cae6c` | 2026-11-24 | #1990 | parity | skipped | tooling/scripts only |  |  | fix(parity): mark any perceptual difference needs-review and make the React reference deterministic (#1990) |
| `f602de936` | 2026-11-23 | #1978 | editor | needs Rune check | todo |  |  | fix(editor): show markdown images from local paths and in table cells (#1978) |
| `69d0fadee` | 2026-11-22 | #1971 | chat | needs Rune check | todo |  |  | fix(chat): show the same agent tabs in the new chat picker as in a chat (#1971) |
| `95ae73cd2` | 2026-11-22 | #1964 | agents | needs Rune check | todo |  |  | fix(agents): stop a finished agent update from blocking later updates (#1964) |
| `6432fe734` | 2026-11-22 | #1969 | terminal | needs Rune check | todo |  |  | fix(terminal): bring the command editor back after a fast alternate-screen enter and leave (#1969) |
| `7aa3ab1ff` | 2026-11-22 | #1968 | settings | needs Rune check | todo |  |  | fix(settings): give project colour swatches a 44px touch target on phones (#1968) |
| `fc585be6b` | 2026-11-20 | #1947 | chat | needs review | todo |  |  | fix(chat): keep the reading position and row heights when the window is minimized (#1947) |
| `ab83ce493` | 2026-11-20 | #1944 | chat | needs Rune check | todo |  |  | fix(chat): keep the chat panel mounted when a launch placeholder becomes its session (#1944) |
| `425d9a37e` | 2026-11-20 | #1943 | chat | needs Rune check | todo |  |  | fix(chat): open the composer on new chat and start the agent on send (#1943) |
| `175b35827` | 2026-11-20 | #1940 | chat-title | in scope | todo |  |  | fix(chat-title): title chats that open with the Orchestrate pill (#1940) |
| `d911ccdbc` | 2026-11-20 | #1942 | chat | needs Rune check | todo |  |  | fix(chat): stack the subagent panel header on narrow widths (#1942) |
| `2d2b7aadf` | 2026-11-20 | #1928 | acp | in scope | todo |  |  | fix(acp): list each sub-agent once and add a default model per agent (#1928) |
| `7c02601ee` | 2026-11-19 | #1918 | acp | in scope | todo |  |  | fix(acp): show one opencode agent and keep opencode-v2 as a legacy alias (#1918) |
| `8c91a52f7` | 2026-11-19 | #1925 | landing | skipped | landing (out of scope) |  |  | fix(landing): update JSON-LD softwareVersion to 0.4.60 (#1925) |
| `24b373131` | 2026-11-19 | #1924 | settings | needs Rune check | todo |  |  | fix(settings): say sub-agent starts over the limit are refused, not queued (#1924) |
| `fd3aec5cb` | 2026-11-19 | #1913 | remote | in scope | todo |  |  | fix(remote): accept the OWNER RIGHTS ACE the token file is created with (#1913) |
| `104308a8f` | 2026-11-18 | #1910 | mobile | needs Rune check | todo |  |  | fix(mobile): stop stray Enter confirms and clear select mode on unmount (#1910) |
| `f7f7549cc` | 2026-11-18 | #1901 | mobile | needs review | todo |  |  | fix(mobile): phone responsiveness audit and touch patterns (#1901) |
| `33f070e9c` | 2026-11-18 | #1892 | terminal | in scope | todo |  |  | fix(terminal): complete command names and quoted paths in the bash command editor (#1892) |
| `90f36a37b` | 2026-11-18 | #1897 | automation | needs Rune check | todo |  |  | fix(automation): keep canvas undo and redo shortcuts working after add-step and redo (#1897) |
| `8fbd5f424` | 2026-11-17 | #1896 | remote | in scope | todo |  |  | fix(remote): find cloudflared in Homebrew dirs when the app starts from the Dock (#1896) |
| `2548d092f` | 2026-11-17 | #1891 | terminal | needs Rune check | todo |  |  | fix(terminal): bring the command editor back after a fullscreen program exits (#1891) |
| `8e71b607f` | 2026-11-17 | #1888 | chat | needs Rune check | todo |  |  | fix(chat): float the status rail on the phone without a gutter (#1888) |
| `3b4741ee1` | 2026-11-17 | #1884 | chat | needs review | todo |  |  | fix(chat): move an empty chat to another agent without a handoff (#1884) |
| `37a682885` | 2026-11-17 | #1875 | chat | needs review | todo |  |  | fix(chat): consistent quick chats flow, plus chat streaming and rail polish (#1875) |
| `c16b9e8ea` | 2026-11-16 | #1858 | chat | in scope | partial | the host recognises a plan tool by its leaf name in any case, dash or namespace spelling, as the renderer's planToolLeaf does, and keeps a bounded copy of the first plan list (tested). The header's one-plan replace in the renderer: P1.2 | `a_plan_tool_is_recognised_in_any_spelling`, `a_name_that_only_contains_a_plan_name_is_not_one`, `the_durable_plan_keeps_a_bounded_copy_of_the_first_list` in `src-tauri/src/acp/session_persistence/normalize_plan_props_tests.rs` | fix(chat): show one plan in the header and replace it in place (#1858) |
| `6cc15a9c4` | 2026-11-15 | #1853 | mcp-catalog | needs review | todo |  |  | fix(mcp-catalog): keep the source card below the search box and the list (#1853) |
| `7bc8868d6` | 2026-11-15 | #1852 | rename-notice | needs Rune check | todo |  |  | fix(rename-notice): re-measure the notice when the window gets its real size (#1852) |
| `cf6584222` | 2026-11-13 | #1839 | - | in scope | todo |  |  | fix: satisfy clippy 1.100 needless\_bool on Linux and Windows (#1839) |
| `62cd10cef` | 2026-11-13 | #1830 | mcp | in scope | partial | An automation's server_id resolves to the enabled entry with that id, else to nothing when a stored item has it as its trimmed id (enabled, disabled or malformed), else to the enabled entry the alias map (bare or in the envelope) maps it to; attaching aliases changes nothing else and gives each entry exactly its aliases; an agent scope lists each named server once in order, over random stored lists and alias maps with padded, duplicate, disabled, malformed and wrongly shaped values (tested in a harness of the production code and in CI). The import that records the aliases (web/mcp_registry.rs), its size bound, and the store and engine wiring: example tests only | `a_server_id_resolves_by_id_then_by_alias`, `an_id_wins_over_a_colliding_alias`, `an_agent_scope_lists_each_named_server_once_in_order` in `src-tauri/src/automation/mcp/alias_props_tests.rs` | fix(mcp): resolve dropped duplicate server ids as aliases in automation steps (#1830) |
| `b979cf3d8` | 2026-11-12 | #1837 | automation | in scope | todo |  |  | fix(automation): send literal MCP tool arguments in their declared JSON type (#1837) |
| `275fc4de3` | 2026-11-12 | #1827 | acp | in scope | tested | acp_err_wire_string never carries the error's raw data or a bearer token in its message: an auth-required or resource-not-found error gets its tag and every other error its provider tag (or none) in front of the error's own message (its code when empty), redacted and cut to 1000 characters, over random codes, messages (empty, with provider wording, longer than the cap) and data (a sentinel string with or without an errorKind or HTTP status) (tested in a harness of the production code and in CI) | `a_reply_carries_the_own_message_behind_its_tag_and_never_the_data` in `src-tauri/src/acp/manager/wire_error_props_tests.rs` | fix(acp): keep raw error data out of prompt, load and resume replies (#1827) |
| `62df29b62` | 2026-11-12 | #1826 | acp | in scope | partial | The check the elicitation path calls with Opener::Remote refuses every http link, loopback or not, and every scheme but https, so a remote device is never sent an http loopback link (tested in a harness of the production code and in CI). Cancelling the elicitation without an event: example tests only | `only_https_and_host_loopback_http_are_opened` in `src-tauri/src/acp/safe_url_props_tests.rs` | fix(acp): cancel a session URL elicitation the host would not open remotely (#1826) |
| `fa9dae69e` | 2026-11-12 | #1824 | canvas | in scope | todo |  |  | fix(canvas): ignore the document argument on Troupe's single-document canvas (#1824) |
| `0c2aff6d2` | 2026-11-12 | #1767 | shell | needs Rune check | todo |  |  | fix(shell): keep the Rail tab track until the pointer leaves the Rail (#1767) |
| `9c8480fe5` | 2026-11-12 | #1823 | chat | in scope | todo |  |  | fix(chat): drop a deleted chat's read marker with its activity record (#1330) (#1823) |
| `784a94e11` | 2026-11-12 | #1821 | mcp | in scope | todo |  |  | fix(mcp): keep the OAuth token on a transient refresh failure and refresh once at a time (#1821) |
| `653318c02` | 2026-11-12 | #1794 | mcp | in scope | todo |  |  | fix(mcp): keep one MCP server list per host on every surface (#1794) |
| `77873a3b5` | 2026-11-12 | #1738 | mcp | in scope | todo |  |  | fix(mcp): skip the stored OAuth token in probes when an Authorization header is set (#1738) |
| `1d5d80b07` | 2026-11-12 | #1814 | acp | needs Rune check | todo |  |  | fix(acp): explain an npx cache entry that lost its package.json (#1814) |
| `90ee4159b` | 2026-11-12 | #1818 | acp | needs Rune check | todo |  |  | fix(acp): send the MCP server list when opening a discovered session (#1818) |
| `aee84171d` | 2026-11-12 | #1817 | remote | needs Rune check | todo |  |  | fix(remote): wrap long remote access errors inside the popover (#1817) |
| `83012e7fd` | 2026-11-12 | #1735 | worktree | in scope | partial | `windows_git_path` rewrites only verbatim paths with a plain twin (tested). Scrubbing the git cwd and operands at each call site: P1.4 | `a_verbatim_path_with_a_plain_twin_is_rewritten`, `a_verbatim_path_without_a_plain_twin_is_kept` in `src-tauri/src/path_validation/props_tests.rs` | fix(worktree): strip Windows verbatim paths before git (#1735) |
| `0cb92e5a0` | 2026-11-12 | #1806 | server | in scope | todo |  |  | fix(server): skip the missing dist-web warning when the UI is embedded (#1806) |
| `f619c6d7e` | 2026-11-12 | #1807 | mcp-catalog | needs Rune check | todo |  |  | fix(mcp-catalog): reserve the real sync row in the source card placeholder (#1807) |
| `48939f336` | 2026-11-12 | #1746 | chat | needs Rune check | todo |  |  | fix(chat): resend hand-off instructions when retrying a failed launch (#1746) |
| `ba5258a5d` | 2026-11-12 | #1804 | rebrand | needs Rune check | todo |  |  | fix(rebrand): show the rename notice after the Toaster subscribes (#1804) |
| `43d5c7951` | 2026-11-11 | #1811 | mcp | in scope | todo |  |  | fix(mcp): finish web OAuth sign-in with a loopback redirect and paste-back (#1811) |
| `5a7b9f631` | 2026-11-11 | #1810 | server | in scope | todo |  |  | fix(server): answer a conditional HEAD with a 304 that has no content-length (#1810) |
| `5aa381ef7` | 2026-11-11 | #1809 | chat | needs Rune check | todo |  |  | fix(chat): show the real title of a chat opened on a watching device (#1809) |
| `2d3bd3572` | 2026-11-10 | #1805 | chat-list | needs Rune check | todo |  |  | fix(chat-list): keep the derived title on watching devices when a turn ends (#1805) |
| `f0ee5db04` | 2026-11-08 | #1792 | bug-report | in scope | todo |  |  | fix(bug-report): accept issue links under both repo names through the rename (#1792) |
| `e71aaedc7` | 2026-11-08 | #1769 | browser | in scope | todo |  |  | fix(browser): count a change event as a finished webkit upload (#1769) |
| `f10be9155` | 2026-11-08 | #1791 | rebrand | skipped | tooling/scripts only |  |  | fix(rebrand): keep the old repo URLs that 0.4.x servers need through the repo rename (#1791) |
| `fdf7ecaa3` | 2026-11-08 | #1790 | ci | needs review | todo |  |  | fix(ci): stop the Windows conformance build running out of memory (#1790) |
| `6f88f97a5` | 2026-11-08 | #1789 | updates | needs Rune check | todo |  |  | fix(updates): tell AUR users to update with yay -S troupe (#1789) |
| `6faac81d5` | 2026-11-07 | #1757 | install | in scope | todo |  |  | fix(install): preload the host libwayland for the Linux AppImage on Wayland (#1757) |
| `b69fdaa2e` | 2026-11-07 | #1756 | mcp-catalog | needs Rune check | todo |  |  | fix(mcp-catalog): reserve the catalog source card's space while status loads (#1756) |
| `581495214` | 2026-11-07 | #1754 | mcp-catalog | in scope | todo |  |  | fix(mcp-catalog): start a fresh delta cache when the stamp predates the snapshot (#1754) |
| `9f2e08d40` | 2026-11-06 | #1740 | chat-list | in scope | todo |  |  | fix(chat-list): publish chat history when the first prompt sets the title (#1740) |
| `990cfa815` | 2026-11-06 | #1722 | build | in scope | todo |  |  | fix(build): fail release builds that lack the figcraft canvas bundle (#1722) |
| `8fc81454b` | 2026-11-06 | #1736 | chat | needs Rune check | todo |  |  | fix(chat): keep busy-retry prompts ahead of follow-ups (#1736) |
| `8b70fc141` | 2026-11-06 | #1715 | backup | needs Rune check | todo |  |  | fix(backup): remove the partial backup folder when a pre-update backup fails (#1715) |
| `947fe45e4` | 2026-11-06 | #1739 | canvas | in scope | todo |  |  | fix(canvas): send the real content-length for head on bundle files (#1739) |
| `04bfb4abf` | 2026-11-06 | #1733 | explorer | needs Rune check | todo |  |  | fix(explorer): reveal and open Windows verbatim paths in the file manager (#1733) |
| `a43cf1beb` | 2026-11-06 | #1706 | chat | in scope | tested | a file-changing tool event keeps every path it claims (its own path, each location, each diff), trimmed, once, in the renderer's order, without blank or over-long ones, capped at the first 256 | `every_claimed_file_is_kept_once_in_order`, `a_call_keeps_its_first_paths_up_to_the_cap` in `src-tauri/src/acp/session_persistence/normalize_paths_props_tests.rs` | fix(chat): claim every diff path of a multi-file edit call (#1706) |
| `c1bcfca8e` | 2026-11-06 | #1718 | automation | in scope | tested | resolve lands where the OS does on a real tree with symlinks into, out of and above the root: exactly canonicalize's answer for a path the OS can walk, the canonical parent plus the new name for a new file, and a refusal only for a walk past / that lands outside the root; path_permitted admits a path exactly when that location is inside the root, over random paths weighted toward a symlink followed by .. and several .. runs (Unix; tested in a harness of the production code and in CI) | `resolve_lands_where_the_os_does` in `src-tauri/src/acp/session/path_resolve_props_tests.rs` | fix(automation): follow a symlink before .. when checking an agent's file path (#1718) |
| `afebdf7b3` | 2026-11-06 | #1516 | acp | in scope | todo |  |  | fix(acp): link Claude shared directories as junctions on Windows (#1516) |
| `2f2ed3259` | 2026-11-06 | #1723 | host-mcp | in scope | todo |  |  | fix(host-mcp): make the plan and title tools visible to Claude agents (#1723) |
| `9cff28d91` | 2026-11-05 | #1704 | shell | needs Rune check | todo |  |  | fix(shell): lock the root document scroller so the workspace cannot rubber-band (#1704) |
| `5c04b9278` | 2026-11-05 | #1721 | nightly | skipped | CI only |  |  | fix(nightly): embed the live MCP registry snapshot in nightly builds (#1721) |
| `f25703338` | 2026-11-05 | #1719 | nightly | needs review | todo |  |  | fix(nightly): embed the figcraft canvas bundle in nightly builds (#1719) |
| `b2a99ea9e` | 2026-11-05 | #1707 | chat-list | in scope | todo |  |  | fix(chat-list): show every chat's Working, Needs you and New activity from the host (#1707) |
| `881051ebc` | 2026-11-04 | #1703 | chat | needs Rune check | todo |  |  | fix(chat): changed files pill lists only files this session edited (#1703) |
| `ec161a42e` | 2026-11-04 | #1701 | chat | needs Rune check | todo |  |  | fix(chat): keep the agent icon on the composer while a launch creates its worktree (#1701) |
| `9fb48ef9b` | 2026-11-04 | #1688 | chat | in scope | partial | the durable record keeps a sub-agent's own call as a trimmed, 512-char, masked title and one masked path (or masks the paths a file-change summary claimed), and its result as the non-blank text blocks in order, cut to 8,000 chars (tested). Restoring them into the chat on reload: P1.4 | `a_child_call_keeps_a_bounded_masked_title`, `a_child_call_keeps_one_masked_path`, `a_subagent_result_keeps_its_bounded_text` in `src-tauri/src/acp/session_persistence/normalize_subagent_props_tests.rs` | fix(chat): keep subagents in the chat history and restore their calls, text and result (#1688) |
| `bd4ac9444` | 2026-11-04 | #1692 | acp | in scope | todo |  |  | fix(acp): answer a reopen of a session the agent already holds without the agent (#1692) |
| `1727c4e9d` | 2026-11-04 | #1687 | automation | in scope | todo |  |  | fix(automation): smooth suggestion and change-event rough edges (#1687) |
| `58066b02e` | 2026-11-04 | #1689 | acp | in scope | todo |  |  | fix(acp): keep the live agent session when a chat reopens on its own agent (#1689) |
| `98baa325d` | 2026-11-03 | #1665 | acp | in scope | partial | SessionCache follows its documented rules over random sequences of register, unregister, appends from the registered or a stale writer, lookups, scans started and finished in any order, and forgets across two sessions: a seed lands only when no forget of its session ran since its ticket and its catalog entry is still registered, and never replaces an entry; an append lands only from the registered writer, and a stale one forgets the session; register, unregister and forget drop the entry (tested in a harness of the production code and in CI). The read path's scan retries and locked rescan, and salvage and delete calling forget: example tests only | `the_cache_follows_the_documented_rules` in `src-tauri/src/acp/session_persistence/session_cache_props_tests.rs` | fix(acp): drop cached commands and controls when salvage rewrites a session log (#1665) |
| `e18ee86bb` | 2026-11-03 | #1684 | canvas | in scope | todo |  |  | fix(canvas): allow the canvas iframe through the release navigation guard (#1684) |
| `1fb8d6c7a` | 2026-11-03 | #1679 | chat | needs Rune check | todo |  |  | fix(chat): restore effort, Fast and other model options together with the model (#1679) |
| `9422c48a1` | 2026-11-03 | #1667 | chat | needs Rune check | todo |  |  | fix(chat): keep the agent icon on chat rows after the agent goes idle (#1667) |
| `903215d79` | 2026-11-03 | #1678 | updater | needs Rune check | todo |  |  | fix(updater): stop the update download sitting at 0% behind the pre-update backup (#1431) (#1678) |
| `5b6f9a945` | 2026-11-03 | #1677 | chat | needs Rune check | todo |  |  | fix(chat): resend a launch prompt the host rejects while another client reopens the chat (#1677) |
| `aaec7a231` | 2026-11-03 | #1676 | chat | needs Rune check | todo |  |  | fix(chat): use the dim focus token on the earlier-steps button (#1676) |
| `44929202b` | 2026-11-03 | #1675 | chat | needs Rune check | todo |  |  | fix(chat): stop a horizontal scrollbar flashing under the transcript when a prompt is sent (#1675) |
| `c8081c492` | 2026-11-03 | #1673 | launcher | needs Rune check | todo |  |  | fix(launcher): stop prewarming the default agent before the saved one restores (#1673) |
| `322f34bd3` | 2026-11-03 | #1672 | perf | needs review | todo |  |  | fix(perf): run the perf toolkit on dev and record where memory goes (#1672) |
| `69a4506ea` | 2026-11-03 | #1671 | updater | needs Rune check | todo |  |  | fix(updater): skip symlinks when backing up app data before an update (#1671) |
| `74516048a` | 2026-11-02 | #1661 | chat | in scope | todo |  |  | fix(chat): restore pending questions and model controls when a chat reopens mid-turn (#1661) |
| `6809265a9` | 2026-11-02 | #1662 | mobile | needs Rune check | todo |  |  | fix(mobile): return the composer to the bottom after the keyboard closes (#1662) |
| `03a8650bb` | 2026-11-02 | #1631 | terminal | needs Rune check | todo |  |  | fix(terminal): add a metric-matched symbol fallback so Nerd Font icons render (#1631) |
| `3ac6bb3af` | 2026-11-02 | #1659 | ui | needs review | todo |  |  | fix(ui): paint every remaining focus ring in the dim focus token (#1659) |
| `40f73992b` | 2026-11-02 | #1658 | chat | needs Rune check | todo |  |  | fix(chat): paint chat focus rings in the dim focus token (#1658) |
| `394242aa4` | 2026-11-02 | #1654 | theme | needs Rune check | todo |  |  | fix(theme): dim the keyboard focus edge in every theme (#1654) |
| `d2da2a4e9` | 2026-11-02 | #1652 | chat | needs review | todo |  |  | fix(chat): drop the white focus edge around the composer card (#1652) |
| `6afab9ba8` | 2026-11-02 | #1651 | agents | needs Rune check | todo |  |  | fix(agents): complete terminal sign-in after the selector closes (#1651) |
| `7b408da8d` | 2026-11-02 | #1645 | agents | in scope | todo |  |  | fix(agents): sign in with a typed API key on desktop and the web (#1645) |
| `d1f48cbf2` | 2026-11-02 | #1646 | chat | needs review | todo |  |  | fix(chat): keep background subagents running after their turn ends (#1646) |
| `5563f8302` | 2026-11-02 | #1650 | server | in scope | todo |  |  | fix(server): keep the onboard systemd unit up when one child is OOM-killed (#1650) |
| `652ce3620` | 2026-11-02 | #1640 | selector | needs Rune check | todo |  |  | fix(selector): sign in to another agent from its model tab (#1640) |
| `91d04d7ad` | 2026-11-02 | #1644 | acp | in scope | todo |  |  | fix(acp): hold Codex device-code sign-in as an agent-level prompt (#1644) |
| `991ea0261` | 2026-11-02 | #1639 | launcher | needs Rune check | todo |  |  | fix(launcher): find the signed-out agent under its Project-scoped key (#1639) |
| `94dc7e4cf` | 2026-11-01 | #1638 | mobile | needs Rune check | todo |  |  | fix(mobile): keep the composer placeholder on one line and focus the editor on tap (#1638) |
| `2f2bd32c3` | 2026-11-01 | #1634 | mobile | needs Rune check | todo |  |  | fix(mobile): re-measure the keyboard spacer on window resize and log keyboard transitions (#1634) |
| `9d91698cc` | 2026-11-01 | #1632 | mobile | needs Rune check | todo |  |  | fix(mobile): drop the drawer status row and give the composer pill the model name (#1632) |
| `a8c9661c2` | 2026-11-01 | #1625 | mobile | needs Rune check | todo |  |  | fix(mobile): leave long-press text selection and Paste to the OS (#1625) |
| `ff555f4bc` | 2026-11-01 | #1621 | web | needs Rune check | todo |  |  | fix(web): reset the reconnect backoff after 20 s of stable connection (#1621) |
| `2f1645c82` | 2026-11-01 | #1620 | mobile | needs review | todo |  |  | fix(mobile): hide the Connected text in the drawer footer (#1620) |
| `eb4337f16` | 2026-11-01 | #1619 | model-picker | needs Rune check | todo |  |  | fix(model-picker): focus the mobile sheet, not its search field (#1619) |
| `e1460c012` | 2026-11-01 | #1614 | browser | needs Rune check | todo |  |  | fix(browser): skip replayed agent tab opens after restart (#1614) |
| `dcf1245f3` | 2026-10-31 | #1615 | acp | needs Rune check | partial | Rune's setup_category reads npx cache damage (a missing cached bin, a damaged entry manifest, a missing module) as spawn only for an npx command, in the same category as React's classifySetupError (tested in Rune, against React's regexes); a command ending in a separator differs (#3191). React's own code: covered by its vitest suite | `rune_and_react_put_a_setup_error_in_the_same_category`, `rune_and_react_agree_on_one_signal_among_decoys` in `apps/rune/crates/model/src/acp/setup_error_category_props_tests.rs` | fix(acp): classify npx cache damage as spawn failure (#1615) |
| `5304212cf` | 2026-10-31 | #1599 | web | in scope | todo |  |  | fix(web): restore pending tool approvals after reconnect (#1599) |
| `2e14cacae` | 2026-10-31 | #1600 | automation | in scope | todo |  |  | fix(automation): address review findings on the automation stack (#1600) |
| `48cd5975c` | 2026-10-31 | #1608 | automations | needs Rune check | todo |  |  | fix(automations): drop in-flight loads after unmount in useAutomationQuery (#1608) |
| `663064240` | 2026-10-31 | #1602 | claude-accounts | needs Rune check | todo |  |  | fix(claude-accounts): switch accounts on a rejected turn and restart reopening chats (#1602) |
| `215da3eac` | 2026-10-31 | #1598 | acp | in scope | tested | For any agent stdout (text, CR, LF, CRLF, invalid UTF-8) read through buffers of 1 to 8 bytes, the bounded reader yields exactly what futures' AsyncBufReadExt::lines yields while every line is within the cap, and a line over the cap ends the stream with one InvalidData error after exactly the lines before it, nothing of the long line yielded (differential against lines(), in a harness of the production code and in CI). Wiring it into the agent connection is one call, not separately tested | `under_the_cap_the_reader_splits_lines_like_async_lines`, `a_line_over_the_cap_ends_the_stream_after_the_lines_before_it` in `src-tauri/src/acp/agent_process/bounded_lines_props_tests.rs` | fix(acp): bound agent stdout line length before buffering (#1598) |
| `e90a25b23` | 2026-10-30 | #1576 | linux | in scope | todo |  |  | fix(linux): install bundled ripgrep outside /usr/bin (#1576) |
| `41f057c7e` | 2026-10-29 | #1562 | chat | needs Rune check | todo |  |  | fix(chat): keep the Add to context button opaque on hover (#1562) |
| `4553e3cd7` | 2026-10-29 | #1558 | server-update | in scope | todo |  |  | fix(server-update): base64-decode manifest signatures before minisign verify (#1558) |
| `7d78f3578` | 2026-10-28 | #1545 | chat | needs Rune check | todo |  |  | fix(chat): open external links only after the confirm dialog's Open (#1545) |
| `83d4bbc41` | 2026-10-28 | #1551 | updater | needs Rune check | todo |  |  | fix(updater): clear stale update toasts and keep a re-checked download ready (#1551) |
| `f9a8dec8e` | 2026-10-28 | #1546 | host-mcp | in scope | todo |  |  | fix(host-mcp): report no active turn as NO\_ACTIVE\_TURN instead of CANVAS\_CLOSED (#1546) |
| `ab04d3033` | 2026-10-27 | #1542 | mcp | needs Rune check | todo |  |  | fix(mcp): open the web OAuth popup without noopener (#1542) |
| `dd7ed0060` | 2026-10-27 | #1539 | mcp | in scope | partial | check_safe_url opens only https, and http to a loopback host for the host opener, and refuses everything else with the documented reason: any whitespace or control character anywhere, http to a non-loopback host, loopback for a remote opener, any other scheme, over schemes in any case, every loopback spelling and look-alike hosts, ports, paths and queries (tested in a harness of the production code and in CI). The OAuth sign-in callers and the MCP_UNSAFE_URL wire code: example tests only | `only_https_and_host_loopback_http_are_opened` in `src-tauri/src/acp/safe_url_props_tests.rs` | fix(mcp): refuse unsafe OAuth sign-in links with MCP\_UNSAFE\_URL (#1539) |
| `9148d590f` | 2026-10-27 | #1525 | chat | in scope | todo |  |  | fix(chat): derive the Changed files panel from live git state (#1525) |
| `7a9f599e6` | 2026-10-27 | #1520 | landing | skipped | landing (out of scope) |  |  | fix(landing): correct JSON-LD version, add real 404 page, fix sitemap (#1520) |
| `1981b6654` | 2026-10-27 | #1515 | terminal | in scope | todo |  |  | fix(terminal): finish PTY teardown in the background so closing a terminal returns at once (#1515) |
| `611c988f7` | 2026-10-27 | #1510 | acp | in scope | todo |  |  | fix(acp): attach MCP servers when a chat is reopened outside Reload (#1510) |
| `68537d18f` | 2026-10-27 | #1444 | linux | needs review | todo |  |  | fix(linux): grant core:window:allow-hide so close hides the window to the tray (#1444) |
| `eb2d1031b` | 2026-10-27 | #1410 | macos | needs review | todo |  |  | fix(macos): declare microphone access so terminal voice tools can record (#1410) |
| `d5992dccb` | 2026-10-26 | #1517 | linux | in scope | todo |  |  | fix(linux): scrub AppImage env from spawned child processes (#1517) |
| `419bce3f8` | 2026-10-24 | #1499 | git | in scope | todo |  |  | fix(git): expand untracked directories in the Changes panel (#1499) |
| `bd44499d3` | 2026-10-24 | #1488 | acp | needs Rune check | todo |  |  | fix(acp): re-apply persisted composer picks when a session's options drift to defaults (#1488) |
| `47a26931d` | 2026-10-24 | #1505 | server | in scope | todo |  |  | fix(server): stop linking GTK/WebKit into termul-server (#1505) |
| `3aab5a0e0` | 2026-10-24 | #1506 | acp | needs Rune check | todo |  |  | fix(acp): stop a deleted server's MCP probe leaking into the next test (#1506) |
| `5b3b0ac50` | 2026-10-23 | #1494 | chat | in scope | partial | a sub-agent's message chunk (non-empty parentToolCallId, any role or content) inserted anywhere never opens a bubble or changes the message fold, nor does any other transparent record; an empty parent id is the main reply's (tested). Keeping background sub-agents running after launch and the reload divider: P1.4 | `a_subagent_chunk_never_changes_the_fold`, `a_transparent_record_never_changes_the_fold`, `an_empty_parent_id_is_not_a_subagents` in `src-tauri/src/acp/session_persistence/normalize_fold_props_tests.rs` | fix(chat): keep background subagents running after launch, and fix the reload divider (#1494) |
| `57e7ab649` | 2026-10-22 | #1491 | chat | needs Rune check | todo |  |  | fix(chat): move the Claude limit warning into the composer card so it is clickable (#1491) |
| `10d342d83` | 2026-10-22 | #1489 | acp | needs Rune check | todo |  |  | fix(acp): disable agent-rejected option values in the selector (#1489) |
| `b15af5454` | 2026-10-20 | #1454 | acp | needs Rune check | todo |  |  | fix(acp): clarify npx package executable not found errors (#1454) |
| `212742ee1` | 2026-10-20 | #1460 | canvas | in scope | todo |  |  | fix(canvas): name the link when an export path leaves the project (#1460) |
| `cd474ae85` | 2026-10-20 | #1462 | canvas | needs Rune check | todo |  |  | fix(canvas): name the canvas document after its file with host.file (#1462) |
| `e056bf3cc` | 2026-10-20 | #1466 | canvas | in scope | todo |  |  | fix(canvas): size export waits by output pixels and deliver late exports (#1466) |
| `2b4f0a4cf` | 2026-10-19 | #1418 | canvas | in scope | todo |  |  | fix(canvas): close the data-loss and agent issues found in the canvas stack reviews (#1418) |
| `44ee38497` | 2026-10-19 | #530 | acp | needs Rune check | partial | Rune's agent_error_text shows the same text as React's formatAcpAgentError (rate-limit copy, stream-interrupt copy, or the message) on every alternative of RATE_LIMIT_PATTERN and STREAM_INTERRUPT_PATTERN and their near-misses, and connection...timed out holds within one line only (tested in Rune, against React's regexes). React's own code: covered by its vitest suite | `rune_and_react_show_the_same_agent_error_text`, `a_connection_timeout_counts_only_on_one_line` in `apps/rune/crates/model/src/acp/setup_error_agent_text_props_tests.rs` | fix(acp): humanize stream and rate-limit agent errors (#530) |
| `1469bee6c` | 2026-10-19 | #1419 | agents | needs Rune check | todo |  |  | fix(agents): keep the sign-in dialog's url row inside the dialog width (#1419) |
| `d292ceb8e` | 2026-10-19 | #1366 | web | needs Rune check | todo |  |  | fix(web): bound fs writes and reads so a blackholed save settles (#1366) |
| `c0ac0429e` | 2026-10-19 | #1387 | chat | needs Rune check | todo |  |  | fix(chat): move agent capabilities into the model tooltip (#1387) |
| `dc34439f0` | 2026-10-19 | #1395 | acp | in scope | todo |  |  | fix(acp): block a Claude account switch to a signed-out account (#1395) |
| `fe4c6dd96` | 2026-10-19 | #1398 | acp | in scope | todo |  |  | fix(acp): read the agent's stdio through tokio so an idle acp-agent thread stays parked (#1398) |
| `7d36cd06d` | 2026-10-19 | #1367 | theme | skipped | no files |  |  | fix(theme): join the LIGHT\_CANVAS\_DARKEN line to satisfy biome ci (#1367) |
| `752a39ca5` | 2026-10-18 | #1383 | explorer | needs Rune check | todo |  |  | fix(explorer): keep verbatim Windows roots valid when listing and showing paths (#1383) |
| `ef9296d80` | 2026-10-17 | #925 | theme | needs Rune check | todo |  |  | fix(theme): soften light canvas brightness (#925) |
| `60430a539` | 2026-10-17 | #928 | chat | needs Rune check | todo |  |  | fix(chat): align and open queued prompts smoothly (#928) |
| `5f54b35da` | 2026-10-17 | #1360 | acp | in scope | todo |  |  | fix(acp): continue a Claude chat in a new session when the new account cannot resume it (#1360) |
| `f49115423` | 2026-10-17 | #909 | acp | needs Rune check | todo |  |  | fix(acp): auto-open the sign-in browser for every desktop agent (#909) |
| `1331ee2d4` | 2026-10-17 | #1361 | e2e | needs review | todo |  |  | fix(e2e): stop the scoped Playwright job flaking on launch, project click and chat title (#1361) |
| `adb76dfa7` | 2026-10-17 | #1357 | editor | needs Rune check | todo |  |  | fix(editor): stop a save racing a rename from recreating the old file (#1357) |
| `30573c9af` | 2026-10-17 | #1359 | terminal | needs Rune check | todo |  |  | fix(terminal): fall back to the App Preferences default shell when opening a terminal at a cwd (#1359) |
| `3abe378fe` | 2026-10-17 | #1351 | acp | in scope | partial | redact_line masks a secret in every shape it covers (named pairs, bearer and basic values, URL passwords, cookies, token shapes) whatever the surrounding text, leaves token counts and plain text unchanged, and a second pass reveals nothing (tested; strict idempotence is #3116). The client message is masked, holds only the RPC error's own message and keeps its first 1,000 characters; client data keeps no secret-named key or secret text after a space at any size, and is sent whole within 4,000 characters of JSON or as its first 4,000 plus an ellipsis (tested, counted in characters). A secret glued to a letter or digit is not masked (#3209) | `no_secret_survives_the_mask`, `a_token_count_is_not_masked`, `plain_text_is_unchanged_and_masking_again_reveals_nothing` in `src-tauri/src/acp/manager/stderr_ring/props_tests.rs`, `a_plain_message_leaves_as_its_first_thousand_characters`, `only_the_rpc_message_leaves`, `no_secret_leaves_in_the_message`, `data_is_sent_whole_or_as_its_first_four_thousand_characters`, `no_secret_leaves_in_the_data`, `no_secret_leaves_in_data_over_the_cap` in `src-tauri/src/acp/events/props_tests.rs` | fix(acp): redact and cap the error data the live agent\_error sends to clients (#1351) |
| `e1d331785` | 2026-10-17 | #1355 | mcp | in scope | todo |  |  | fix(mcp): refresh an expired OAuth token on a new chat instead of deleting it (#1355) |
| `e81733931` | 2026-10-17 | #1356 | terminal | in scope | todo |  |  | fix(terminal): re-issue only the target terminal's claim when recovering a lost rotation (#1356) |
| `82ee05784` | 2026-10-17 | #1353 | acp | needs Rune check | todo |  |  | fix(acp): tag the slash-command seq with its log epoch instead of a recovery flag (#1332) (#1353) |
| `4eaa848b6` | 2026-10-17 | #1341 | git | in scope | partial | parse_wsl_path reads every accepted spelling of a WSL path (a \\\\, // or \\\\?\\UNC\\ prefix, either share host in any case, \\ and / separators, repeated or trailing) as the share it named, the distro and the non-empty parts under /; a path on another host is never WSL; host_path maps any Linux path git prints back to a path that reads as the same location; WSLENV keeps what it held and adds the runner variables (tested in a harness of the production code and in CI). The wsl.exe command itself, its 15s minimum wait and the Windows-only wsl_target switch: example tests or Windows only; the Change list's status error: renderer | `a_wsl_path_reads_as_its_share_distro_and_linux_path`, `a_path_git_prints_maps_back_to_the_share`, `a_path_on_another_host_is_not_wsl`, `the_runner_env_is_added_to_wslenv` in `src-tauri/src/trackers/git_tracker/wsl_props_tests.rs` | fix(git): run git inside WSL for projects on WSL paths (#1341) |
| `dfbb7a982` | 2026-10-17 | #1346 | chat | needs Rune check | todo |  |  | fix(chat): keep repeated messages on scroll-back and size splice bands from the source (#1346) |
| `3ebfea47a` | 2026-10-17 | #1327 | acp | in scope | partial | The reopened chat's last-turn error comes from the newest turn boundary only: a prompt_complete with stopReason error, timeout or crashed reports it with the error object's string message, integer code and string providerCode, and a later user_prompt or agent_switch clears it, over random logs mixing other record types and wrongly typed fields (tested in a harness of the production code and in CI). Recording the error in the terminator (events.rs, turn.rs) and the renderer side: not covered | `the_newest_turn_boundary_decides_the_error_banner`, `a_later_prompt_or_switch_clears_a_failure` in `src-tauri/src/acp/session_payload/last_turn_error_props_tests.rs` | fix(acp): restore the last turn's error banner when a failed chat is reopened (#1327) |
| `db8a95b39` | 2026-10-17 | #1342 | chat | needs Rune check | todo |  |  | fix(chat): page scroll-back across agent-switch seams (#1342) |
| `82f94a8a5` | 2026-10-17 | #1338 | ui | needs Rune check | todo |  |  | fix(ui): run global context menu actions on the right-clicked field (#1338) |
| `8e6fe53ce` | 2026-10-17 | #1340 | acp | in scope | todo |  |  | fix(acp): coalesce concurrent forced registry fetches on the host (#1340) |
| `58c0d254b` | 2026-10-17 | #1339 | mcp | in scope | todo |  |  | fix(mcp): don't join a probe started before an OAuth token change (#1339) |
| `730ebec7a` | 2026-10-17 | #1318 | acp | needs Rune check | todo |  |  | fix(acp): read switch re-splice sources from the host on desktop (#1318) |
| `aab229ea8` | 2026-10-17 | #1322 | mcp | needs Rune check | todo |  |  | fix(mcp): clear OAuth and auto-probe state when an MCP server is deleted (#1322) |
| `357d674b8` | 2026-10-17 | #1319 | terminal | needs Rune check | todo |  |  | fix(terminal): recover a lost desktop claim rotation through list\_preserved (#1319) |
| `c81cd2dc0` | 2026-10-17 | #1326 | explorer | needs Rune check | todo |  |  | fix(explorer): move open editor tabs when cut and paste moves their file (#1326) |
| `39a77296f` | 2026-10-17 | #1328 | worktree | in scope | todo |  |  | fix(worktree): drop merge preview fields the IPC reply never carried (#1328) |
| `cec0f8e7d` | 2026-10-17 | #1325 | acp | needs Rune check | todo |  |  | fix(acp): close the slash-command seq guard gaps on cleanup, new log epoch and abandoned splices (#1304) (#1325) |
| `139af37e1` | 2026-10-17 | #1315 | worktree | in scope | todo |  |  | fix(worktree): create junctions natively instead of through cmd mklink (#1315) |
| `43dc2954e` | 2026-10-17 | #1317 | chat | in scope | todo |  |  | fix(chat): key cross-surface unread reads by host log epoch (#1317) |
| `91b7807ad` | 2026-10-17 | #1306 | prefs | needs Rune check | todo |  |  | fix(prefs): flush a pending prefs retry at quit and page hide (#1306) |
| `c52b314dc` | 2026-10-17 | #1312 | git | in scope | tested | a checkout of anything but an existing branch is refused and uncommitted edits survive; a real branch still switches | `a_checkout_of_anything_but_a_branch_is_refused_and_keeps_edits`, `a_checkout_of_a_real_branch_still_switches` in `src-tauri/src/trackers/git_tracker/checkout_props_tests.rs` | fix(git): refuse checkout-branch names that are not branches (#1312) |
| `da499a4ce` | 2026-10-17 | #1307 | acp | needs Rune check | todo |  |  | fix(acp): force Retry onto a fresh agent when closeSession is unsupported (#1307) |
| `d25e25cf1` | 2026-10-17 | #1314 | chat | needs Rune check | todo |  |  | fix(chat): treat a boolean Fast mode option as the Fast toggle and cap the picker height (#1314) |
| `fd8694bf7` | 2026-10-17 | #1309 | terminal | needs Rune check | todo |  |  | fix(terminal): skip the exit notification for a terminal the user closed (#1309) |
| `ef2963c4c` | 2026-10-17 | #1313 | acp | in scope | partial | the last-line probe finds the last record's seq however long its line is, newline or not, and nothing for a torn or foreign line (tested). Flooring the marker at both logs: P1.4 | `the_probe_finds_the_last_records_seq_at_any_length` in `src-tauri/src/acp/session_persistence/last_line_props_tests.rs` | fix(acp): stop the interrupted marker reusing a tool call's seq (#1313) |
| `a2adce7f1` | 2026-10-17 | #1308 | explorer | needs Rune check | todo |  |  | fix(explorer): keep an open file's tab and unsaved edits on rename (#1308) |
| `28227a548` | 2026-10-17 | #1229 | acp | needs Rune check | todo |  |  | fix(acp): stop desktop scroll-up from skipping messages after a stale cached copy (#1229) |
| `9e60ff873` | 2026-10-17 | #1305 | worktree | in scope | todo |  |  | fix(worktree): preview merges with git merge-tree (#1305) |
| `05cc50779` | 2026-10-17 | #913 | agents | needs Rune check | todo |  |  | fix(agents): stack welcome sign-in actions above the prompt (#913) |
| `284c9ba73` | 2026-10-17 | #1248 | chat | in scope | tested | a large rewrite past MAX_LCS_CELLS is counted by unique-line anchors, and for distinct lines with sparse edits the counts equal the exact LCS counts, as the live diff shows | `a_large_rewrite_of_distinct_lines_counts_exactly` in `src-tauri/src/acp/session_persistence/diff_stat_props_tests.rs` | fix(chat): match restored Changed files counts to the live diff on large rewrites (#1248) |
| `eeb92153a` | 2026-10-17 | #1296 | acp | in scope | partial | Rune model: within one log, the newest record's command list wins in any order through either path; another log or an unpointed list always installs (tested). Host newest_command_list carrying its seq: P1.4 | `the_newest_records_list_wins_in_any_order`, `a_new_log_or_an_unpointed_list_always_installs` in `apps/rune/crates/model/src/acp/commands_props_tests.rs` | fix(acp): skip slash-command lists older than the one a session holds (#1296) |
| `ff6da6fa4` | 2026-10-17 | #1241 | search | in scope | partial | relativize_rg_line with root_prefix_for reads every rg line back as exactly its root-relative path with / separators, for Unix and Windows roots (verbatim or not, trailing separator or not, ignored-looking segments); the ignore verdict depends on the relative path only; a sibling dir sharing the root's name, and the root itself with or without its separator, never read back (tested in a harness of the production code and in CI). collect_file_hits' ranking, caps and batching, the web handler and the explorer's resolution: example tests only | `an_rg_line_reads_back_as_its_root_relative_path` in `src-tauri/src/commands/search_rg_line_props_tests.rs` | fix(search): return root-relative file-name hits on desktop and open them in the explorer (#1241) |
| `df527b900` | 2026-10-17 | #1249 | acp | in scope | todo |  |  | fix(acp): check the agent registry on every surface and warn when the check fell back to the cache (#1249) |
| `36f477e5e` | 2026-10-17 | #1188 | chat | needs Rune check | todo |  |  | fix(chat): show agent error code and data in the error notice (#1188) |
| `bb25216f6` | 2026-10-17 | #1291 | acp | needs Rune check | partial | Rune names the same resolver path as React's RESOLVER_FAILURE_PATTERN for a one-line failure (case, or-not-executable / on-PATH, separators, spacing, a pair of quotes, Windows paths) (tested); a failure followed by more lines and doubled quotes differ (#3188) | `rune_and_react_name_the_same_path_on_one_line` in `apps/rune/crates/model/src/acp/setup_error_resolver_props_tests.rs` | fix(acp): keep only resolver-worded spawn errors verbatim (#1291) |
| `55fbfbef7` | 2026-10-17 | #1292 | projects | needs Rune check | todo |  |  | fix(projects): keep a newer failed prefs save's retry when an older save succeeds (#1292) |
| `ec57b4559` | 2026-10-17 | #1252 | chat | in scope | todo |  |  | fix(chat): keep installed skills and list them in Settings (#1252) |
| `83e7cb974` | 2026-10-17 | #1191 | chat | in scope | todo |  |  | fix(chat): keep a chat on its live agent after a turn-scoped agent\_error (#1191) |
| `5860540f7` | 2026-10-17 | #1282 | mcp | needs Rune check | todo |  |  | fix(mcp): re-probe after an OAuth change once the in-flight probe ends (#1282) |
| `987ba877a` | 2026-10-17 | #1121 | acp | in scope | todo |  |  | fix(acp): run agent chats and the Claude auth preflight with the project env (#1121) |
| `7631dffba` | 2026-10-17 | #1205 | acp | in scope | todo |  |  | fix(acp): refuse http redirects and cap the body on the registry fetch (#1205) |
| `2eec145a3` | 2026-10-17 | #1206 | acp | in scope | tested | Over random shim roots of live (lock held), dead (lock free), live and dead staging, and legacy (no lock) host dirs, sweeping removes exactly the dead non-staging dirs and never a live, staging or legacy one or its contents, and a claimed dir survives sweeps while held and is swept once dropped (real files and locks, sweeping until done to tolerate a forked child briefly holding a dead lock; in a harness of the production code and in CI). The manager's call into the sweep is one line, not separately tested | `a_sweep_removes_exactly_the_dead_hosts_dirs`, `a_claimed_dir_is_swept_only_after_its_host_is_gone` in `src-tauri/src/acp/browser_shim/sweep_props_tests.rs` | fix(acp): sweep browser-shim dirs left by killed hosts (#1206) |
| `4103e3ff3` | 2026-10-17 | #1211 | acp | needs Rune check | todo |  |  | fix(acp): attach to a discovered session's live turn instead of failing the reopen (#1211) |
| `f42b20684` | 2026-10-17 | #1223 | chat | needs Rune check | todo |  |  | fix(chat): link file paths and resolve images in subagent details (#1223) |
| `6d9beb101` | 2026-10-17 | #1242 | mobile | needs Rune check | todo |  |  | fix(mobile): return focus after a sheet hands off to settings or New project (#1242) |
| `4fce804fd` | 2026-10-17 | #1245 | fs | in scope | todo |  |  | fix(fs): close an open tab when its file is deleted on desktop (#1245) |
| `cc6bc57ee` | 2026-10-17 | #1289 | git | in scope | todo |  |  | fix(git): stop waiting on git's pipes shortly after git exits (#1289) |
| `50d275d6b` | 2026-10-17 | #1239 | chat | needs Rune check | todo |  |  | fix(chat): show change kind on Changed files rows and stop opening deleted files (#1239) |
| `21359c1d8` | 2026-10-17 | #1221 | chat | needs Rune check | todo |  |  | fix(chat): open bare #L line fragments in prose and terminal paths at the cited line (#1221) |
| `765d090af` | 2026-10-17 | #1244 | web | in scope | todo |  |  | fix(web): label buffered session events by what the catalog knows (#1244) |
| `bcb420eef` | 2026-10-17 | #1225 | acp | needs Rune check | todo |  |  | fix(acp): skip unopened chats on a Claude account switch (#1225) |
| `7fb12ca89` | 2026-10-17 | #1198 | window | needs Rune check | todo |  |  | fix(window): wait for the close-time window geometry write before quitting (#1198) |
| `6ef53c1d5` | 2026-10-17 | #1284 | git | in scope | todo |  |  | fix(git): refuse a desktop branch switch to a name that is not a branch (#1284) |
| `a6a27cdda` | 2026-10-17 | #1285 | explorer | needs Rune check | todo |  |  | fix(explorer): delete every selected entry from Delete (N) and the Delete key (#1285) |
| `60cb53eea` | 2026-10-17 | #1224 | chat | needs Rune check | todo |  |  | fix(chat): scroll to in-message anchors instead of opening the external-link modal (#1224) |
| `91ba25fed` | 2026-10-17 | #1216 | web | in scope | todo |  |  | fix(web): say explicitly when a session's turn has ended (#1216) |
| `15e8032b2` | 2026-10-17 | #1196 | web | needs Rune check | todo |  |  | fix(web): hold the connection lamp and announcements through a sub-second reconnect (#1196) |
| `b0232e9f8` | 2026-10-17 | #1178 | prefs | needs Rune check | todo |  |  | fix(prefs): retry a failed project prefs save and keep saves in call order (#1178) |
| `f7760eb0b` | 2026-10-17 | #1277 | worktree | in scope | todo | the `-` guard on the merge target duplicates `git check-ref-format`'s own refusal, so dropping it changes nothing observable; needs an end-to-end merge preview test: P1.4 |  | fix(worktree): reject option-like target branches in merge preview and execute (#1277) |
| `3e72893c6` | 2026-10-17 | #1215 | worktree | needs Rune check | todo |  |  | fix(worktree): open the create modal from its shortcut and drop dead ones (#1215) |
| `4c4e7b09f` | 2026-10-17 | #1280 | browser | needs Rune check | todo |  |  | fix(browser): let the consent strip retry after a failed respond (#1280) |
| `57c9c6027` | 2026-10-17 | #1179 | chat | needs Rune check | todo |  |  | fix(chat): list grouped ACP select models in the composer picker (#1179) |
| `c1b5b6ce6` | 2026-10-17 | #1217 | settings | needs Rune check | todo |  |  | fix(settings): stop saying Termul retains the experimental acp capability (#1217) |
| `5d9e07bb5` | 2026-10-17 | #1180 | docs | in scope | todo |  |  | fix(docs): track docs/adr and remove links to missing ADR files (#1180) |
| `1e92e87e4` | 2026-10-17 | #1279 | chat | needs Rune check | todo |  |  | fix(chat): fall back to the image icon for a malformed local image URI (#1279) |
| `ae17109b3` | 2026-10-17 | #1276 | log | needs Rune check | todo |  |  | fix(log): log an unhandled rejection with no reason instead of dropping it (#1276) |
| `a03c6232e` | 2026-10-17 | #1278 | git | in scope | todo |  |  | fix(git): send a command id when a web client creates a branch (#1278) |
| `8d6521410` | 2026-10-17 | #1187 | file-explorer | in scope | todo |  |  | fix(file-explorer): fold path case only when the host filesystem does (#1187) |
| `0ead773ae` | 2026-10-17 | #1275 | acp | in scope | todo |  |  | fix(acp): parse native-binary npm shims so the Claude CLI probe launches (#1275) |
| `3f9773e9f` | 2026-10-17 | #1186 | acp | needs Rune check | todo |  |  | fix(acp): restore a live turn's tool cards when the web UI reopens it (#1186) |
| `d325f47d2` | 2026-10-17 | #1250 | chat | needs Rune check | todo |  |  | fix(chat): keep a slash command where the user typed it (#1250) |
| `f36ee5d13` | 2026-10-17 | #1253 | chat | needs Rune check | todo |  |  | fix(chat): fold a finished tool-call group once activity moves past it (#1253) |
| `439872b72` | 2026-10-17 | #1243 | web | in scope | partial | The embedded assets' validators follow RFC 9110: an entity-tag list reads back as its tags' opaque parts in order (weak markers, commas inside tags, any optional whitespace), If-None-Match names a resource exactly on * or a listed tag equal to its own by weak comparison across header lines, Vite-hashed /assets/ paths are pinned and everything else revalidates (tested in a harness of the production code and in CI). The remote log-line acceptance in the same commit: not covered | `an_entity_tag_list_reads_back_as_its_opaque_parts`, `if_none_match_names_the_resource_by_weak_comparison`, `hashed_assets_are_pinned_and_everything_else_revalidates` in `src-tauri/src/web/assets/props_tests.rs` | fix(web): revalidate embedded shell files and log verified remote errors (#1243) |
| `923f0121f` | 2026-10-17 | #1234 | acp | needs Rune check | todo |  |  | fix(acp): re-authenticate on mid-session auth expiry for prompts, option setters and session/list (#1234) |
| `bddb5f3a8` | 2026-10-17 | #1236 | web | in scope | partial | The command receipt ledger behind a write that outlives its deadline follows a model through random first sights, resends, completions, dropped and released guards and clock advances: only an id the ledger does not hold runs, a different request under the same id is a conflict, a resend gets the recorded outcome while kept and Unknown once only the bare id is left or the guard was dropped, waits exactly while the run it found is in flight, and both stores age and stay bounded oldest-first (tested in a harness of the production code and in CI). The route deadline middleware itself: example tests only | `the_ledger_follows_its_model` in `src-tauri/src/web/command_ledger/model_props_tests.rs` | fix(web): answer /git and /worktree routes that outlive a deadline (#1236) |
| `8d3577f14` | 2026-10-17 | #1237 | acp | in scope | partial | newest_command_list returns the list of the newest whole commands_update line of this session and schema (None when that line carries no list), over random logs with other record types, another session's or schema's lists, payloads nesting the type, blank lines, lines longer than the scan's first 16 KiB block and a torn or unterminated last line; a missing log has no list (tested in a harness of the production code and in CI). The per-session cache, its update on append and the tail payload's use of it: example tests only | `the_backward_scan_finds_the_newest_command_list`, `a_missing_log_has_no_command_list` in `src-tauri/src/acp/session_persistence/command_list_props_tests.rs` | fix(acp): serve the last slash-command list in session payloads and snapshot recovery (#1237) |
| `5cc717a57` | 2026-10-17 | #1231 | - | in scope | todo |  |  | fix: kill Windows process trees on timeout and bound the exit cleanup (#1231) |
| `b70014c67` | 2026-10-17 | #1232 | acp | needs Rune check | todo |  |  | fix(acp): keep late-advertised options and scope the armed composer to the target (#1232) |
| `0e92c1be7` | 2026-10-17 | #1208 | acp | in scope | todo |  |  | fix(acp): stop rescanning whole session logs on resume and quit (#1208) |
| `80ca4c5d4` | 2026-10-17 | #1219 | worktree | in scope | partial | a default worktree target is only built from plain folder names, so it stays inside `.termul/worktrees` (tested). `--` before positional git args and branch-collision classification: P1.4 | `a_default_worktree_target_never_leaves_the_worktrees_folder` in `src-tauri/src/worktree/props_tests.rs` | fix(worktree): validate create names and git args, classify branch collisions (#1219) |
| `d839db609` | 2026-10-16 | #1222 | acp | needs Rune check | todo |  |  | fix(acp): move a queued send to the final session when a resume redirects a switched chat (#1222) |
| `1ce187b52` | 2026-10-16 | #1195 | terminal | needs Rune check | todo |  |  | fix(terminal): keep split UTF-8 characters intact in detached terminal output (#1195) |
| `077374b65` | 2026-10-16 | #1194 | chat | needs Rune check | todo |  |  | fix(chat): show a keyboard-focus ring on the Queued header (#1194) |
| `db64a5a5c` | 2026-10-16 | #1199 | icons | needs Rune check | todo |  |  | fix(icons): match compound extensions like .test.ts and .d.ts to their Material icons (#1199) |
| `8b4a03248` | 2026-10-16 | #1233 | browser | needs Rune check | todo |  |  | fix(browser): keep agent tabs, overlays and consent prompts in sync with the screen (#1233) |
| `dba2dda4c` | 2026-10-16 | #1228 | renderer | needs Rune check | todo |  |  | fix(renderer): route the last legacy toasts through sonner and delete the Radix toast stack (#1228) |
| `3acc04ec2` | 2026-10-16 | #1214 | mcp | in scope | todo |  |  | fix(mcp): coalesce identical concurrent MCP probes on the host (#1214) |
| `bf8170c01` | 2026-10-16 | #1218 | acp | needs Rune check | todo |  |  | fix(acp): keep the live-switch band across reinstall, recovery, and multi-hop chains (#1218) |
| `272aaf865` | 2026-10-16 | #1204 | acp | needs Rune check | todo |  |  | fix(acp): keep warm-pool slots pointing only at live sessions (#1204) |
| `7dca2623e` | 2026-10-16 | #1202 | chat | needs Rune check | todo |  |  | fix(chat): rebuild file pills and Unicode or CRLF skill chips on resumed chats (#1202) |
| `a4c241f0e` | 2026-10-16 | #1193 | chat | needs Rune check | todo |  |  | fix(chat): wrap long unbroken text inside the user message bubble (#1193) |
| `1f7e2d6d5` | 2026-10-16 | #1209 | acp | in scope | todo |  |  | fix(acp): stop rescanning unsalvageable session logs and clean up index temps (#1209) |
| `1795cb96f` | 2026-10-16 | #1213 | mcp | needs Rune check | todo |  |  | fix(mcp): re-probe edited MCP servers and retry disconnected probes (#1213) |
| `dec9219dd` | 2026-10-16 | #1203 | acp | in scope | tested | a chat that opens with skills (framed as formatPromptWithSkills does, after an optional /command) is titled from the user's text, or the skill names in parentheses when there is none; a prompt without skills has no skills title (tested; a skill name with a combining mark is #3144) | `a_skills_prompt_is_titled_from_the_user_text` in `src-tauri/src/acp/session_persistence/normalize_skill_title_props_tests.rs` | fix(acp): title skill-framed sessions from the user text (#1203) |
| `f98fd3a68` | 2026-10-16 | #1207 | acp | needs Rune check | todo |  |  | fix(acp): queue sends made while a chat is still launching (#1207) |
| `cbbd03603` | 2026-10-16 | #1200 | chat | needs Rune check | todo |  |  | fix(chat): close four chat rendering gaps (#1200) |
| `3f30f4cbd` | 2026-10-16 | #1185 | browser | needs Rune check | todo |  |  | fix(browser): stop popups rendering under the browser and fix zoomed browser bounds (#1185) |
| `1199b8ba3` | 2026-10-16 | #1177 | chat | needs review | todo |  |  | fix(chat): smooth streaming word animation (steady words, streamdown 2.7.0, lower stagger) (#1177) |
| `dab7f9a44` | 2026-10-16 | #1176 | git | in scope | todo |  |  | fix(git): stop the all-repo git refresh from freezing Termul and recover a crashed WebView2 (#1176) |
| `d2901d898` | 2026-10-15 | #1174 | chat | needs Rune check | todo |  |  | fix(chat): show the selected model in the chats sidebar (#1174) |
| `02730599a` | 2026-10-15 | #1172 | chat | needs Rune check | todo |  |  | fix(chat): open triggers after a pill and prefix commands on pick (#1172) |
| `d02989a5a` | 2026-10-15 | #1175 | shell | needs Rune check | todo |  |  | fix(shell): show the Termul mark first on hover-capable devices (#1175) |
| `7de96686c` | 2026-10-15 | #1167 | prefs | needs Rune check | todo |  |  | fix(prefs): keep saving groups after a failed project prefs read (#1167) |
| `917ca3dbf` | 2026-10-15 | #1170 | acp | in scope | todo |  |  | fix(acp): memoize the host-start sweep and drop repeated command lists (#1170) |
| `08e100448` | 2026-10-15 | #1171 | chat | needs Rune check | todo |  |  | fix(chat): make a stopped chat's status signals agree and drop the struck-through tab title (#1171) |
| `945131b78` | 2026-10-15 | #1168 | chat | needs Rune check | todo |  |  | fix(chat): keep an idle-stopped chat's transcript on screen and drop its "Needs you" (#1168) |
| `4e21453c7` | 2026-10-15 | #1166 | chat | needs Rune check | todo |  |  | fix(chat): resume an idle-stopped chat on typing or send instead of "Session closed" (#1166) |
| `602daac0d` | 2026-10-15 | #1165 | acp | needs Rune check | todo |  |  | fix(acp): reinstall chats from the host, not a stale cached transcript (#1165) |
| `c514e735d` | 2026-10-15 | #1164 | editor | in scope | todo |  |  | fix(editor): stop the open-tab reload loop caused by file reads reported as changes (#1164) |
| `9f0bc302b` | 2026-10-15 | #1162 | chat | needs Rune check | todo |  |  | fix(chat): stop Queued header shrinking on press and match Changed files text sizes (#1162) |
| `97af8308d` | 2026-10-15 | #1160 | terminal | needs Rune check | todo |  |  | fix(terminal): replay output missed while a terminal was cached (#1123, #795) (#1160) |
| `eb17dc861` | 2026-10-14 | #1159 | desktop | needs Rune check | todo |  |  | fix(desktop): hide to tray on window close instead of quitting and killing agents (#1146) (#1159) |
| `b444d521d` | 2026-10-14 | #1158 | editor | needs Rune check | todo |  |  | fix(editor): highlight .astro component files (#1158) |
| `79e329ca6` | 2026-10-14 | #1130 | ssh | needs Rune check | todo |  |  | fix(ssh): follow-ups from the workspace review (#1130) |
| `2844b978e` | 2026-10-14 | #1145 | mobile | needs Rune check | todo |  |  | fix(mobile): show the file-type icon on Editors rows in the drawer (#1145) |
| `ab10da377` | 2026-10-14 | #1144 | web | needs Rune check | todo |  |  | fix(web): resume a running turn quietly after a background socket drop (#1144) |
| `eb99f41d4` | 2026-10-14 | #1143 | client | needs Rune check | todo |  |  | fix(client): keep a project pick when a stale chat route runs again (#1143) |
| `a509c8aef` | 2026-10-14 | #953 | sidebar | needs Rune check | todo |  |  | fix(sidebar): scroll the Add Project submenu when the list is long (#953) |
| `c9fea6e85` | 2026-10-13 | #1100 | ui | needs Rune check | todo |  |  | fix(ui): trap focus in ConfirmDialog and return it to the real trigger (#1100) |
| `ee871c295` | 2026-10-13 | #1099 | build | needs review | todo |  |  | fix(build): silence the Vite jsx and PostCSS from warnings on dev start (#1099) |
| `a2889d2cf` | 2026-10-13 | #1107 | acp | needs Rune check | todo |  |  | fix(acp): keep the chat live when Claude hits a usage limit (#1107) |
| `f21b68824` | 2026-10-12 | #1090 | ci | needs review | todo |  |  | fix(ci): add aarch64 linux ripgrep sidecar so termul-server arm64 builds (#1090) |
| `71cc29353` | 2026-10-12 | #1085 | acp | in scope | todo |  |  | fix(acp): stop Windows agent process leaks and console flashes (#1085) |
| `92a7f9df4` | 2026-10-12 | #1083 | ui | needs Rune check | todo |  |  | fix(ui): consistent neutral focus state for every text field and select (#1083) |
| `5715b6aab` | 2026-10-12 | #1077 | web | in scope | todo |  |  | fix(web): probe held sockets, wait to confirm lost prompts and tier transcript flushes (#1077) |
| `a35363823` | 2026-10-12 | #1076 | acp | in scope | partial | tail repair keeps a whole final record of any length that lacks its newline, and terminates it (tested). Prompt-resend dedupe and turn terminators: P1.4 | `repairing_a_torn_tail_keeps_every_whole_record` in `src-tauri/src/acp/session_persistence/torn_tail_props_tests.rs` | fix(acp): dedupe prompt resends, write turn terminators and harden host audit findings (#1076) |
| `203603104` | 2026-10-12 | #1063 | shell | needs Rune check | todo |  |  | fix(shell): put the side panel resize handle on the main container border (#1063) |
| `3c3f1debc` | 2026-10-12 | #1062 | shell | needs Rune check | todo |  |  | fix(shell): folder icon for rail groups and groups/projects section headers (#1062) |
| `270858748` | 2026-10-11 | #1058 | shell | needs Rune check | todo |  |  | fix(shell): align rail icons, mono-style group rows, drop rail project search (#1058) |
| `bd4f56314` | 2026-10-11 | #1040 | chat | needs Rune check | todo |  |  | fix(chat): re-filter chat tab ownership on index load and keep non-portable tabs over manifest restore (#903) (#1040) |
| `781a1bcf3` | 2026-10-11 | #1056 | git | needs Rune check | todo |  |  | fix(git): import the write-gate hook from its new path in the Diff tab (#1056) |
| `06bc870ec` | 2026-10-11 | #1049 | chat | needs Rune check | todo |  |  | fix(chat): keep claude question prompts in the stepper when they carry \_custom companions (#1049) |
| `3e61d885a` | 2026-10-10 | #991 | chat | needs Rune check | todo |  |  | fix(chat): keep agent chats in their own project across switches and needs-you opens (#991) |
| `790aa0ced` | 2026-10-10 | #990 | chat | in scope | partial | a file-changing call's added and removed counts are the lines outside a longest common subsequence of the old and new text (any line endings, absent or empty sides), reversing an edit swaps them, and a call's stat sums its diff items (tested). Persisting the panel across reload and reconnect: P1.4 | `small_edits_count_the_lines_outside_a_longest_common_subsequence`, `reversing_an_edit_swaps_its_counts`, `a_calls_diff_stat_sums_its_diff_items` in `src-tauri/src/acp/session_persistence/diff_stat_props_tests.rs` | fix(chat): persist changed-files panel across reload and reconnect (#990) |
| `b5cec9b9c` | 2026-10-10 | #988 | acp | in scope | todo |  |  | fix(acp): launch claude-code mode without an OS keychain (#988) |
| `e6c831cd4` | 2026-10-10 | #986 | mobile | needs Rune check | todo |  |  | fix(mobile): clip over-long drawer row titles and marquee overflow (#986) |
| `199ebc8d7` | 2026-10-10 | #983 | web,server | in scope | todo |  |  | fix(web,server): attribute project-switch sessions server-side and clear stale trackers (#983) |
| `4da4e5d0e` | 2026-10-09 | #971 | acp | in scope | todo |  |  | fix(acp): fall back to legacy session models when no model config option (#971) |
| `cf1c2a70e` | 2026-10-09 | #981 | mobile | needs Rune check | todo |  |  | fix(mobile): back closes the remaining overlays (#981) |
| `0ab821cd7` | 2026-10-09 | #982 | mobile | needs Rune check | todo |  |  | fix(mobile): toasts clear the measured dock and key bar (#982) |
| `1e2c47bbd` | 2026-10-09 | #980 | mobile | needs Rune check | todo |  |  | fix(mobile): drawer and Files sheet dead ends and focus (#980) |
| `42e8f78c9` | 2026-10-09 | #975 | mobile | needs Rune check | todo |  |  | fix(mobile): keep phone text fields at 16px to stop iOS zoom (#975) |
| `ec48edc6c` | 2026-10-09 | #978 | mobile | needs Rune check | todo |  |  | fix(mobile): reconcile focus return, drawer opener and toast offset (#978) |
| `8b5267d06` | 2026-10-09 | #977 | mobile | needs Rune check | todo |  |  | fix(mobile): one project-switch path for sheet and palette (#977) |
| `7af0ef3e0` | 2026-10-09 | #967 | build | in scope | todo |  |  | fix(build): add custom-protocol feature and guard raw release builds (#967) |
| `74c40e975` | 2026-10-09 | #968 | window | in scope | todo |  |  | fix(window): harden main-window startup show against hangs and Wayland (#968) |
| `008edb7c3` | 2026-10-09 | #966 | chat | needs Rune check | todo |  |  | fix(chat): render markdown-link file references as open-in-editor buttons (#966) |
| `eb30656db` | 2026-10-09 | #965 | install | needs review | todo |  |  | fix(install): run curl-piped installer and drop disabled Homebrew macOS requirement (#965) |
| `02ab2f778` | 2026-10-09 | #952 | mobile | needs review | todo |  |  | fix(mobile): shell live region and touch-size a11y floor (#952) |
| `76fee09dc` | 2026-10-09 | #956 | mobile | needs review | todo |  |  | fix(mobile): system back closes every overlay (#956) |
| `3a68958cd` | 2026-10-09 | #955 | mobile | needs Rune check | todo |  |  | fix(mobile): palette, TOC, snapshots, split pane, Files breadcrumb (#955) |
| `1f78e4a37` | 2026-10-09 | #912 | acp | in scope | todo |  |  | fix(acp): accept Antigravity MCP server/discover (#912) |
| `0d23ef30f` | 2026-10-09 | #947 | mobile | needs Rune check | todo |  |  | fix(mobile): 44px labelled terminal key bar (#947) |
| `dc8d2fcf5` | 2026-10-09 | #958 | updater | needs Rune check | todo |  |  | fix(updater): model the downloaded store state in the update toast test (#958) |
| `f580dc178` | 2026-10-08 | #936 | acp | in scope | todo |  |  | fix(acp): render agent multi-question elicitations as styled question cards (#936) |
| `a88ceaafb` | 2026-10-08 | #923 | chat | needs Rune check | todo |  |  | fix(chat): prevent duplicate image paste attachments (#923) |
| `7f4b1ea2a` | 2026-10-07 | #933 | acp | in scope | tested | only the last user prompt can be open; it closes on a later agent switch, a completion that names it, or any completion when it has no name; a null or empty turnId is no name. Checked on every log of up to 5 records (177,656 logs) | `only_the_last_prompt_can_be_open_in_every_log_of_up_to_five_records` in `src-tauri/src/acp/session_persistence/open_turn_props_tests.rs` | fix(acp): stop resurrecting superseded turns in persisted turn\_active (#933) |
| `32f646319` | 2026-10-07 | #921 | acp | needs review | todo |  |  | fix(acp): un-stick dead turns — reopen never attaches to dead agents, dead-agent chats always close (#921) |
| `de641b953` | 2026-10-07 | #911 | acp | in scope | todo |  |  | fix(acp): align the Codex client with stable ACP duties (#911) |
| `7d6def8f3` | 2026-10-06 | #920 | web | needs review | todo |  |  | fix(web): stamp isGitRepo from the git-branch probe so the launcher shows the worktree picker (#920) |
| `7d2469757` | 2026-10-06 | #919 | web | needs review | todo |  |  | fix(web): optimistic project-switch layout swap + cross-project tab-leak guards, Playwright e2e suite (#919) |
| `60178b3f5` | 2026-10-06 | #918 | web | needs Rune check | todo |  |  | fix(web): reload at #/c/&lt;sessionId&gt; lands on the running chat instead of the restored terminal (#918) |
| `432f50277` | 2026-10-05 | #914 | web | needs Rune check | todo |  |  | fix(web): #907 web launcher selection/restore + WS reconnect token halt (#914) |
| `9db44a46d` | 2026-10-05 | #906 | acp | needs Rune check | todo |  |  | fix(acp): bound streaming coalesce buffer and agent-controlled tool-call payloads (#906) |
| `e1c86742d` | 2026-10-05 | #889 | server | in scope | todo |  |  | fix(server): backpressure the session writer instead of dropping burst records (#889) |
| `fb18fbee2` | 2026-10-05 | #892 | acp | in scope | todo |  |  | fix(acp): keep session state on reopen and prefer resume (#892) |
| `2f9f8bc37` | 2026-10-04 | #888 | chat | needs review | todo |  |  | fix(chat): re-subscribe instead of resume when a turn is still active after reload (#888) |
| `d88b13948` | 2026-10-04 | #887 | acp | in scope | todo |  |  | fix(acp): append interrupted markers after writer drain on shutdown (#887) |
| `79d37c39d` | 2026-10-04 |  | ui | needs review | todo |  |  | fix(ui): raise mobile header and context-bar touch targets to 44px |
| `b4db26651` | 2026-10-04 | #885 | server | in scope | todo |  |  | fix(server): resolve --state-dir before HOME/XDG defaults (#885) |
| `23f65a528` | 2026-10-04 |  | server | in scope | todo |  |  | fix(server): post-merge union repair for session persistence tests + fold parity with #842 markers |
| `4c39b7c22` | 2026-10-04 |  | server,web | in scope | partial | shared claims stay at 8 or fewer, the primary always verifies, and the newest 7 shared stay live (tested). The fs-watcher filter: P1.4 | `shared_claims_stay_bounded_and_the_primary_always_verifies` in `src-tauri/src/pty/claims/props_tests.rs` | fix(server,web): CodeRabbit fixes for shared-claim cap and fs-watcher filters (#851, #856) |
| `22ef32b97` | 2026-10-04 | #851 | server | in scope | no property | lint-only: it rewrites the claim digest fold `a = a \| b` as `a \|= b` (the same operation on `subtle::Choice`) and adds a lint attribute to `holder_count`, so no property can fail without it. The registry it touches is covered by the model tests listed with 853edc8f9 |  | fix(server): clippy cleanups in shared-claim verification (#851) |
| `853edc8f9` | 2026-10-04 |  | web | in scope | partial | a shared claim is only issued for the terminal's own project, and the whole claim registry (share, verify, rotate, revoke, remove, generation-checked writes across terminals and project bindings) follows a model (tested). Terminal restart UX and the web reaper: P1.4/P1.5 | `shared_claims_stay_bounded_and_the_primary_always_verifies` in `src-tauri/src/pty/claims/props_tests.rs`; `the_registry_follows_its_model`, `a_credential_never_opens_another_terminal` in `src-tauri/src/pty/claims/model_props_tests.rs` | fix(web): terminal restart UX, multi-device PTY attach + web reaper, explorer FS watcher (#850 #851 #856) |
| `72ac25a74` | 2026-10-04 |  | web | needs Rune check | todo |  |  | fix(web): derive open turn on resumeLiveSession; clear accepted turns on agent crash (#838, #846) |
| `26eeca34b` | 2026-10-04 | #836 | server | in scope | todo |  |  | fix(server): dispatch note\_session\_registered through the EventSink trait (#836) |
| `fd43c8566` | 2026-10-04 |  | server | in scope | partial | fold_counts (the heal's recount, built on the writer's fold_step) gives the same message_count as fold_session_records' materialized messages, and counts exactly the tool calls and updates, over random shuffled logs of prompts (with handoff preambles), steers, agent and thought chunks (text, empty text, image, link, no content, subagent), tool events, completed, cancelled and interrupted turns, agent switches and plan updates (tested in a harness of the production code and in CI); untyped chunk content diverges (#3379, pinned by an ignored test). The writer's inline bookkeeping, the heal write-back, replay-hole termination, chunk fan-out and turnActive: example tests only | `the_index_count_matches_the_materialized_transcript`, `an_untyped_empty_chunk_is_counted_alike` (ignored, #3379) in `src-tauri/src/acp/session_persistence/fold_count_props_tests.rs` | fix(server): terminate replay on durable holes, fan out agent chunks, derive turn state (#836 #846 #847 #838 #844c) |
| `c84bcc790` | 2026-10-04 | #844 | web | needs Rune check | todo |  |  | fix(web): generation-gate catalog cache invalidation; restore type imports (#844) |
| `106879a57` | 2026-10-04 |  | server | in scope | partial | Over every combination of XDG_STATE_HOME and HOME (unset, empty, absolute, relative), with no --state-dir or path override: without a relative value the state dir is absolute and the sessions dir and projects file sit in it (or are both absent); a relative XDG_STATE_HOME never places sessions or projects, nor a relative HOME the sessions dir (tested under the config env lock, in a harness of the production code and in CI). The state dir still takes a relative value, and the projects file a relative HOME: #3296, kept as an ignored test | `the_default_paths_share_one_root`, `relative_state_values_are_ignored_where_839_fixed_them`, ignored `the_default_paths_share_one_root_with_relative_values` (#3296) in `src-tauri/src/web/config/paths_props_tests.rs` | fix(server): CodeRabbit fixes for state-dir precedence and question grace (#839, #841) |
| `15c996f1a` | 2026-10-04 | #837 | server,web | in scope | todo |  |  | fix(server,web): CodeRabbit fixes for the agent reaper and adoption reuse (#837) |
| `61fab083d` | 2026-10-04 | #837 | server | in scope | todo |  |  | fix(server): redact session id in cross-agent reopen rejection log (#837) |
| `00982e795` | 2026-10-04 |  | web | needs Rune check | todo |  |  | fix(web): mobile touch polish, updater + remote-access gating, notification doc (#843, #859) |
| `34e1f2f95` | 2026-10-04 | #840 | web | needs Rune check | todo |  |  | fix(web): launcher defaults to a configured agent on web (#840) |
| `ca71d5f06` | 2026-10-04 | #857 | server | in scope | todo |  |  | fix(server): guard immutable asset cache against the SPA fallback (#857) |
| `1d60d2a66` | 2026-10-04 |  | acp/web | in scope | todo |  |  | fix(acp/web): reuse host-owned agent on web reload + reject mid-turn cross-agent resume + idle agent reaper; gate web prewarm (#837, #840) |
| `fd9cce9f3` | 2026-10-04 |  | server | in scope | todo |  |  | fix(server): make file-names route testable — drop Deserialize on DTO, local urlencoding + test DTOs |
| `b01c67092` | 2026-10-04 |  | web | needs Rune check | todo |  |  | fix(web): gate desktop-only UI and add web-safe default keybindings (#843, #858) |
| `c46c99951` | 2026-10-04 |  | web | in scope | todo |  |  | fix(web): clear web filename-search state in test reset; correct endpoint doc param |
| `cdb79315b` | 2026-10-04 |  | web,server | in scope | todo |  |  | fix(web,server): @mention filename search transport, sessionless project switch, active-project restore (#848, #849, #855) |
| `c7d555d56` | 2026-10-04 |  | web | in scope | todo |  |  | fix(web): filename search transport, sessionless project switch, active project restore (#848 #849 #855) |
| `662cc6c19` | 2026-10-04 |  | server | in scope | todo |  |  | fix(server): state-dir derived defaults, question disconnect grace, interrupted turn markers (#839, #841, #842) |
| `6098b6433` | 2026-10-03 | #861 | server | in scope | partial | With no linked Connect app origin, origin_allowed lets a WebSocket upgrade or state-changing request through exactly when its origin is a valid http(s) origin that is listed or names the request's own host and port (letter case, trailing dot, default ports), refuses lookalikes and origins with a path, query, fragment, user info or space, passes reads and requests without an Origin, and an allow-list entry matches every spelling of itself and no other (tested against a parts-based oracle, in a harness of the production code and in CI). Linked Connect app origins (accepted regardless of the allow-list and Host), the CORS headers, the Host allow-list and the env/CLI parsing: example tests only | `a_checked_request_is_allowed_only_from_its_own_or_a_listed_origin`, `reads_and_requests_without_an_origin_pass`, `a_listed_origin_matches_every_spelling_of_itself`, `a_host_without_a_port_is_the_default_port` in `src-tauri/src/web/origin/props_tests.rs` | fix(server): validate request origin (#861) |
| `65cffbf40` | 2026-10-03 | #860 | terminal | needs review | todo |  |  | fix(terminal): refocus xterm on a touch tap after blur (#860) |
| `ace3ad93d` | 2026-10-03 | #833 | acp | in scope | todo |  |  | fix(acp): carry wire error code and arg key names in browser boundary logs (#833) |
| `8899e836e` | 2026-10-03 | #831 | acp | in scope | todo |  |  | fix(acp): reuse the session agent tab on navigate; no auto-open for explicit tabIds (#831) |
| `7c545a79e` | 2026-10-03 | #830 | ui | needs Rune check | todo |  |  | fix(ui): render browser consent in the focused surface (in-chat card replaces centered modal) (#830) |
| `54ec546f2` | 2026-10-03 | #829 | acp | in scope | todo |  |  | fix(acp): evaluate browser page scripts via Windows CDP with transport-scoped bridge fallback (#829) |
| `ae85ffa6b` | 2026-10-03 | #826 | ui | needs Rune check | todo |  |  | fix(ui): open agent browser tabs in a dedicated right 2/3 pane (#826) |
| `0d89ae1bd` | 2026-10-03 | #827 | acp | in scope | partial | TermulBrowserInput::parse reads flat, nested and mixed browser calls alike: the arguments are the nested ones plus the flat ones not nested (nested wins), a top-level element wins and a nested one is otherwise hoisted, no arguments read as null, through parse and serde alike; a wrongly typed action, element, args or call is rejected as invalid_params and the rejection quotes no argument value (tested in a harness of the production code and in CI). navigate/new_tab requiring a url, and the rejection logs: example tests only | `flat_and_nested_calls_parse_alike`, `a_wrongly_typed_call_is_rejected_without_quoting_values` in `src-tauri/src/acp/host_mcp/browser_input_props_tests.rs` | fix(acp): accept flat and nested browser tool params (#827) |
| `993a8aace` | 2026-10-02 | #809 | acp | in scope | partial | loading a log cut at any byte returns exactly the records written in full (tested). Reconciling last_seq and the seq-intruder salvage on recover(): P1.4 | `loading_a_torn_log_returns_every_record_written_in_full` in `src-tauri/src/acp/session_persistence/torn_tail_props_tests.rs` | fix(acp): heal crash-corrupted session history instead of failing resume (#809) |
| `46cec5a68` | 2026-10-01 | #792 | acp | needs Rune check | todo |  |  | fix(acp): drop warm-pool slots on renderer-initiated teardown (#792) |
| `1924e67af` | 2026-10-01 | #781 | ci | skipped | CI only |  |  | fix(ci): notarize and staple the macOS DMG in release workflow (#781) |
| `697e4d68d` | 2026-10-01 | #780 | build | in scope | todo |  |  | fix(build): resolve Rust 1.99 clippy/deprecation failures on stable CI (#780) |
| `00fde4c0b` | 2026-10-01 | #779 | acp | needs review | todo |  |  | fix(acp): make signal-reaper cfg check compile-time to satisfy clippy (#779) |
| `8997865fe` | 2026-10-01 | #776 | acp | in scope | todo |  |  | fix(acp): force the SIGCHLD reaper for repo-root Cargo builds (#776) |
| `c2cd9016e` | 2026-10-01 | #775 | acp | in scope | todo |  |  | fix(acp): merged agent-switch timeline UX — icon parity, leak-proof reopen, bounded summary (#775) |
| `b64375407` | 2026-09-30 | #765 | renderer | needs Rune check | todo |  |  | fix(renderer): keep chat panel mounted across session remap (#765) |
| `f960a113b` | 2026-09-30 | #764 | acp | needs Rune check | todo |  |  | fix(acp): composer option fidelity for launch + armed agent switch (#764) |
| `e8520d948` | 2026-09-29 | #761 | renderer | needs Rune check | todo |  |  | fix(renderer): morph the agent launcher composer onto the live chat composer (#761) |
| `bde15fb2b` | 2026-09-29 | #754 | worktree | in scope | todo |  |  | fix(worktree): drop invalid --progress flag breaking every isolated agent launch (#754) |
| `26385ad51` | 2026-09-29 | #750 | renderer | needs Rune check | todo |  |  | fix(renderer): reveal explorer hide + grow center-dropped tabs (#750) |
| `28dcddbd9` | 2026-09-29 | #751 | acp | in scope | todo |  |  | fix(acp): persist desktop turnId + canonicalize twin text so scroll-up stops doubling the first prompt (#751) |
| `66be17d61` | 2026-09-29 | #741 | acp | in scope | todo |  |  | fix(acp): dedupe skill:-promoted commands against injected skills in slash menu (#741) |
| `307746e07` | 2026-09-29 | #740 | acp | needs Rune check | todo |  |  | fix(acp): dedupe scroll-up backfill by content, not just message id (#740) |
| `746c62ba7` | 2026-09-28 | #732 | agents | needs Rune check | todo |  |  | fix(agents): preserve Factory Droid update state (#732) |
| `673581538` | 2026-09-28 | #736 | acp | needs Rune check | todo |  |  | fix(acp): render skill chips on resumed chats via wire-to-display reconstruction (#736) |
| `1f5903409` | 2026-09-28 | #733 | acp | in scope | todo |  |  | fix(acp): restore full scroll-back on resumed chats via fold-safe tail window (#733) |
| `fcd6f71f6` | 2026-09-28 | #734 | ui | skipped | CSS only |  |  | fix(ui): restore custom app-wide scrollbar (#734) |
| `d2f211744` | 2026-09-28 | #729 | acp | needs Rune check | todo |  |  | fix(acp): authenticate on session auth-required instead of preemptively (#729) |
| `48c9c1c8f` | 2026-09-27 | #727 | chat | needs Rune check | todo |  |  | fix(chat): require path evidence before linkifying slash-separated tokens (#727) |
| `787099cf8` | 2026-09-26 | #724 | chat | needs Rune check | todo |  |  | fix(chat): render command pill highlight in chat timeline + background-free chips (#724) |
| `5b4f0e375` | 2026-09-26 | #723 | chat | needs Rune check | todo |  |  | fix(chat): render file paths and markdown images without \[blocked\] indicators (#723) |
| `0dcda4dfc` | 2026-09-26 | #722 | acp | needs Rune check | todo |  |  | fix(acp): remove Starting agent banner from chat pane top (#722) |
| `d468cdbbb` | 2026-09-27 | #720 | acp | needs Rune check | todo |  |  | fix(acp): logging hygiene in acp-store — log-api routes and redaction (#720) |
| `a2e9f8188` | 2026-09-20 | #716 | server | in scope | todo |  |  | fix(server): anti-bug remediation — git route guards, branch ops, shell fallback (#716) |
| `c1411bc23` | 2026-09-17 | #714 | ux | in scope | todo |  |  | fix(ux): mobile UX + web honesty remediation round 2 (#714) |
| `ec58b60b2` | 2026-09-16 | #713 | remote | in scope | todo |  |  | fix(remote): keep cloudflared pipes drained after URL is found (#713) |
| `62f091330` | 2026-09-16 | #712 | acp | needs Rune check | todo |  |  | fix(acp): first-wins dedupe for promoted model/thought\_level options (#712) |
| `5f5a5b2cd` | 2026-09-16 | #685 | desktop | in scope | todo |  |  | fix(desktop): re-grant fs scope for restored project roots after restart (#685) |
| `75fc324fd` | 2026-09-16 | #692 | - | needs Rune check | todo |  |  | fix: add SSH profile delete context menu and unify SSH hover reveal (#692) |
| `4988e6a82` | 2026-09-16 | #693 | acp | needs Rune check | todo |  |  | fix(acp): log remaining pre-persistence MCP JSON rejection branches (#693) |
| `bdafe4b47` | 2026-09-16 | #703 | acp | in scope | todo |  |  | fix(acp): ephemeral warm pool with no synthetic prompts (#703) |
| `4d8be5dea` | 2026-09-16 | #706 | renderer | needs Rune check | todo |  |  | fix(renderer): payload-authoritative replay dedup on reconnect (#706) |
| `676ba4493` | 2026-09-16 | #701 | renderer | needs Rune check | todo |  |  | fix(renderer): multi-method agent auth progression (#701) |
| `cc185c14e` | 2026-09-16 | #707 | renderer | needs Rune check | todo |  |  | fix(renderer): responsive phone layout below 767px (#707) |
| `0be5793b6` | 2026-09-16 | #710 | server | in scope | todo |  |  | fix(server): seed observer session in delete\_session broadcast test (#710) |
| `85fad2046` | 2026-09-16 | #699 | renderer | needs Rune check | todo |  |  | fix(renderer): load chat history after WS history-mode handshake (#699) |
| `e3e1be735` | 2026-09-16 | #700 | renderer | needs Rune check | todo |  |  | fix(renderer): failed-session lifecycle with working retry and no corpse tabs (#700) |
| `1293b19f3` | 2026-09-16 | #704 | server | in scope | partial | The terminal snapshot a client reads on attach follows a model over random seeds, events of every kind and removes on two terminals: a spawn-time seed fills only an absent cwd, so a tracked cwd wins in either order and a seed before any event is kept; each event sets its own field, a lifecycle event leaves the snapshot alone, an exit marks it exited, remove clears it; a subscriber receives every event in order (tested in a harness of the production code and in CI). The rest of the bundle (binary-frame close, store key and value caps, agent summaries, the resume replay marker, delete_session): example tests only | `the_snapshot_follows_seeds_events_and_removes` in `src-tauri/src/trackers/terminal_events/snapshot_props_tests.rs` | fix(server): protocol hygiene bundle (binary close, store caps, agent identity, delete session) (#704) |
| `d93ac3f00` | 2026-09-16 | #702 | server | in scope | todo |  |  | fix(server): agent auth error code, read-only opens, subscribe not\_found (#702) |
| `410edc5f3` | 2026-09-16 | #698 | acp | in scope | todo |  |  | fix(acp): never persist replayed history on session load/resume (#698) |
| `f569475d5` | 2026-09-16 | #697 | server | in scope | partial | The default projects file (no flag or env) lives in the state dir, beside the sessions dir, for every combination of XDG_STATE_HOME and HOME without a relative value, and ignores a relative XDG_STATE_HOME (tested). It still takes a relative HOME: #3296. The onboard and server_main wiring: not covered | `the_default_paths_share_one_root`, `relative_state_values_are_ignored_where_839_fixed_them` in `src-tauri/src/web/config/paths_props_tests.rs` | fix(server): persist project registry across restarts by default (#697) |
| `ba36dc895` | 2026-09-15 | #696 | server | in scope | todo |  |  | fix(server): fail-closed web auth token gate for public binds (#696) |
| `24de7e6dc` | 2026-09-15 | #691 | acp | needs Rune check | todo |  |  | fix(acp): accept Claude Desktop object-map headers in MCP JSON import (#691) |
| `bbedc4142` | 2026-09-01 | #688 | - | needs review | todo |  |  | fix: default new terminal and ACP session cwd to main project root (#688) |
| `9a551b569` | 2026-09-01 | #687 | server | in scope | partial | A login shell is trusted only as an absolute path to an existing file named exactly like a known login shell, and the choice is SHELL when trusted, else the account database's shell when trusted, else /bin/sh (tested with real files in a temp dir, in a harness of the production code and in CI). The onboard env file's SHELL/HOME lines and the sh -lc probe fallback: not covered | `the_login_shell_is_the_first_trusted_choice` in `src-tauri/src/pty/env_refresh/props_tests.rs` | fix(server): resolve login PATH under systemd for agent spawns (#687) |
| `025c47951` | 2026-08-27 | #679 | security | in scope | todo |  |  | fix(security): redact session IDs in logs and sanitize path taint (#679) |
| `984f972be` | 2026-08-27 | #676 | chat | needs Rune check | todo |  |  | fix(chat): resolve changed-files panel path from ACP locations field (#676) |
| `81fa66996` | 2026-08-27 | #675 | acp | in scope | todo |  |  | fix(acp): read only tail records from disk for lazy-load chat history (#675) |
| `2d4fa4d29` | 2026-08-27 | #672 | acp | in scope | todo |  |  | fix(acp): strip verbatim cwd prefix so session/resume works on Windows (#672) |
| `eb57601bf` | 2026-08-26 | #670 | chat | needs Rune check | todo |  |  | fix(chat): resolve composer cursor dead-space and add multi-line scroll (#670) |
| `f77d692e3` | 2026-08-24 | #665 | web | needs Rune check | todo |  |  | fix(web): remove no-op window controls, relocate panel toggles to panel sides (#665) |
| `e4bbd87b0` | 2026-08-24 | #661 | browser | needs Rune check | todo |  |  | fix(browser): resync webview bounds after creation to stop split-pane overflow (#661) |
| `61e0e356c` | 2026-08-23 | #659 | web | in scope | todo |  |  | fix(web): consume attach snapshot + auto-detect project git branch (#659) |
| `a91b1cc08` | 2026-08-23 | #651 | release | in scope | todo |  |  | fix(release): validate SHA256SUMS entries against published asset names (#651) |
| `bc77ecca5` | 2026-08-22 | #655 | web | needs Rune check | todo |  |  | fix(web): detect isGitRepo on project creation for existing git repos (#655) |
| `f8ffe33dd` | 2026-08-22 | #654 | web | in scope | todo |  |  | fix(web): show worktree picker when server admits writes, not by hostname guess (#654) |
| `f5ee80a2a` | 2026-08-22 | #652 | web | in scope | todo |  |  | fix(web): allow remote fs/git writes on standalone termul-server via opt-in flag (#652) |
| `00f17190c` | 2026-08-18 | #643 | chat | needs review | todo |  |  | fix(chat): compact MCP badge with inline icon and scrollable popover (#643) |
| `7080717a9` | 2026-08-17 | #638 | file-explorer | in scope | todo |  |  | fix(file-explorer): mobile back button returns to parent, not root (#638) |
| `704201da1` | 2026-08-14 | #636 | web | in scope | todo |  |  | fix(web): reopen durable writer on subscribe and instant reconnect on long background (#636) |
| `6cf2f5214` | 2026-08-13 | #633 | acp | needs Rune check | todo |  |  | fix(acp): recover web rate\_limited turn-busy to queue on host→web switch (#633) |
| `fd913359e` | 2026-08-13 | #630 | acp | in scope | todo |  |  | fix(acp): remove background title agent; use set\_session\_title MCP tool only (#630) |
| `2740bcb5e` | 2026-08-13 | #629 | plan | needs Rune check | todo |  |  | fix(plan): ensure termul-plan fence opener sits on its own line so it renders as a PlanPanel (#629) |
| `4790bbe0b` | 2026-08-13 | #627 | plan | needs Rune check | todo |  |  | fix(plan): render termul-plan fence as PlanPanel via ChatMarkdownCode delegation (#627) |
| `0e6d0e751` | 2026-08-13 | #626 | renderer | needs Rune check | todo |  |  | fix(renderer): switch native-menu hook to bubble phase so global menu opens (#626) |
| `81339e9a3` | 2026-08-13 | #625 | chat | needs Rune check | todo |  |  | fix(chat): drive @-mention file picker via ripgrep sidecar (#625) |
| `716fc40a8` | 2026-08-13 | #622 | acp | needs Rune check | todo |  |  | fix(acp): show worktree chats in Chats sidebar (#622) |
| `305d57e7f` | 2026-08-13 | #621 | acp | in scope | todo |  |  | fix(acp): reinstall durable writer before session/load to prevent event-drop race (#621) |
| `b9bdc35e3` | 2026-08-12 | #619 | acp | needs Rune check | todo |  |  | fix(acp): show only Termul-created sessions in Chats tab (#619) |
| `525b50b16` | 2026-08-12 | #618 | acp | in scope | todo |  |  | fix(acp): restore chat history and session titles (#618) |
| `1c4f8870b` | 2026-08-12 | #617 | acp | in scope | todo |  |  | fix(acp): route host plans to active session (#617) |
| `c4cf1efbd` | 2026-08-12 | #616 | acp | in scope | todo |  |  | fix(acp): web background-resume transport timeout and relay cleanup (#616) |
| `e85b36dc4` | 2026-08-11 | #612 | chat | needs Rune check | todo |  |  | fix(chat): place open-file action last (#612) |
| `0db28698d` | 2026-08-11 | #609 | acp | in scope | todo |  |  | fix(acp): reinstall durable writer on session reopen + dedup warmup and unload flush (#609) |
| `d71996012` | 2026-08-11 | #604 | chat | needs Rune check | todo |  |  | fix(chat): render launcher + chat input placeholder text (#604) |
| `b4a00ceae` | 2026-08-11 | #608 | chat | needs Rune check | todo |  |  | fix(chat): always scroll ConfigChip option lists (#608) |
| `42c405fd5` | 2026-08-11 | #606 | chat | needs Rune check | todo |  |  | fix(chat): make agent mode picker scrollable (#606) |
| `caf1fa0eb` | 2026-08-11 | #602 | chat | needs Rune check | todo |  |  | fix(chat): preserve streamdown code line breaks (#602) |
| `1cfcd6347` | 2026-08-11 | #601 | acp | in scope | todo |  |  | fix(acp): persist desktop prompts before dispatch + reconcile relay sequence after background title (#601) |
| `6bb00448a` | 2026-08-11 | #597 | skills | needs Rune check | todo |  |  | fix(skills): resolve project root for skill discovery in worktree sessions (#597) |
| `79f2f1fcb` | 2026-08-11 | #598 | acp | needs Rune check | todo |  |  | fix(acp): apply pending launcher model across all ACP agents (#598) |
| `9d2eebda4` | 2026-08-10 | #594 | acp | in scope | todo |  |  | fix(acp): include worktree fields in session-creation initializers (#594) |
| `46265ca76` | 2026-08-10 | #592 | - | needs Rune check | todo |  |  | fix: web client non-secure-context + cross-OS parity (GH-587/588/589) (#592) |
| `ff98cebc2` | 2026-08-10 | #582 | updater | in scope | todo |  |  | fix(updater): route insider/nightly manifest fetch through Rust to bypass CSP/CORS (#582) |
| `6b6991b9f` | 2026-08-09 | #580 | nightly | needs review | todo |  |  | fix(nightly): disable standalone-server cache-on-failure (port release.yml 048205fa) (#580) |
| `ec628eca2` | 2026-08-09 | #579 | mobile | needs Rune check | todo |  |  | fix(mobile): clamp AgentLauncher empty-state horizontal overflow at 390px (CAP-5) (#579) |
| `064ccd008` | 2026-08-09 | #578 | web-resume | needs Rune check | todo |  |  | fix(web-resume): agent ID remap + URL-based chat routing for refresh survival (#578) |
| `d74e4d897` | 2026-08-09 | #577 | nightly | needs review | todo |  |  | fix(nightly): server-binary sign path + Windows NSIS-only + MSI-optional scripts (#577) |
| `aa47e9cde` | 2026-08-08 | #576 | release | skipped | tooling/scripts only |  |  | fix(release): normalize updater asset names (space-&gt;dot) to fix 404 downloads (#576) |
| `be7f1c8a5` | 2026-08-08 | #574 | release | skipped | CI only |  |  | fix(release): publish\_release reads server artifact at root (upload-artifact flattens server-collected/ contents) (#574) |
| `02b8f8c93` | 2026-08-08 | #572 | release | skipped | CI only |  |  | fix(release): use absolute path for termul-server signer sign (tauri CLI resolves relative paths from repo root, not the step's working-directory) (#572) |
| `ac06afc3f` | 2026-08-08 | #570 | release | skipped | CI only |  |  | fix(release): drop --target from termul-server build (binary lands at target/release/) + diagnostic find (#570) |
| `048205fa3` | 2026-08-08 | #568 | release | skipped | CI only |  |  | fix(release): drop APPLE\_\* env from tauri-action (unsigned macOS like v0.4.8) + disable standalone-server cache-on-failure (#568) |
| `6bdca4dd4` | 2026-08-08 | #566 | release | skipped | CI only |  |  | fix(release): gate macOS preflight + codesign verify via env.APPLE\_CERTIFICATE (secrets context unavailable in step if) (#566) |
| `1ca4d8a92` | 2026-08-08 | #562 | release | skipped | CI only |  |  | fix(release): make macOS Apple preflight + codesign verification optional when APPLE\_CERTIFICATE unset (#562) |
| `67247f176` | 2026-08-07 | #557 | web | in scope | todo |  |  | fix(web): reconcile /fs/\* containment policy with git/skills/search (CAP-2) (#557) |
| `f3bf4d119` | 2026-08-07 | #556 | web | in scope | todo |  |  | fix(web): bind shared-live project\_root to active project (CAP-1/CAP-8) (#556) |
| `80bd3be9e` | 2026-08-07 | #554 | acp | in scope | todo |  |  | fix(acp): restore click-to-install, host-aware catalog, and web agent auth (#554) |
| `c8d52eaf3` | 2026-08-06 | #552 | - | in scope | todo |  |  | fix: address CodeRabbit review findings from CAP-6 PR (#551) (#552) |
| `a6903d5cc` | 2026-08-05 | #544 | editor | needs Rune check | todo |  |  | fix(editor): keep editor open on save, add auto-save and explorer file actions (#544) |
| `ab3a138db` | 2026-08-04 | #541 | acp | needs Rune check | todo |  |  | fix(acp): restore persisted tool calls when resuming chat history (#541) |
| `dc0ea7088` | 2026-08-03 | #534 | acp | in scope | todo |  |  | fix(acp): polish agent chat design foundations (#534) |
| `4797e88a8` | 2026-08-03 | #533 | acp | needs Rune check | todo |  |  | fix(acp): slow streamed text fade with per-word stagger for smooth word reveal (#533) |
| `43d6cc1c9` | 2026-08-03 | #532 | acp | needs Rune check | todo |  |  | fix(acp): stop leaking \[blocked\] type names into chat tool call rendering (#532) |
| `3e14073ea` | 2026-08-03 | #531 | acp | needs Rune check | todo |  |  | fix(acp): align skill chip caret with transparent textarea padding (#531) |
| `1e1d1f96f` | 2026-08-03 | #524 | - | needs Rune check | todo |  |  | fix: format turn duration as h/m/s and collapse needs-attention turns (#524) |
| `0cfe1c3a8` | 2026-08-02 | #523 | - | needs Rune check | todo |  |  | fix: unify chat composer slash/chip parity across launcher and chatbox (#523) |
| `6ec7f80fa` | 2026-08-02 | #520 | acp | in scope | partial | race_turn ends a turn as a model of its rules dictates on a paused clock, over random completion times and answers, activity pings, user cancels, idle limits and hard caps: the earliest of completion, cancel, activity and deadline acts; activity moves the idle deadline; a cancel returns what the prompt answers within the grace, else Cancelled; a deadline calls the cancel hook once and returns a typed idle or hard timeout unless the prompt answers within the grace with anything but Cancelled (tested in a harness of the production code and in CI). Reading the limits from settings and env, the caller's cancel hook and the renderer setting: example tests only | `a_turn_ends_as_its_deadlines_and_events_dictate` in `src-tauri/src/acp/manager/race_turn_props_tests.rs` | fix(acp): replace total turn timeout with idle deadline + 3h hard cap (#520) |
| `9cb47fe1e` | 2026-08-02 | #521 | - | needs Rune check | todo |  |  | fix: align skill chips with caret and stop duplicate launch bubbles (#521) |
| `29804fce8` | 2026-08-02 | #518 | acp | needs Rune check | todo |  |  | fix(acp): stream chat text with opacity fadeIn instead of blur (#518) |
| `802d29064` | 2026-08-02 | #515 | acp | in scope | todo |  |  | fix(acp): resume sessions from backend watermark on refresh so running work survives reload (#515) |
| `f62220f4e` | 2026-08-02 | #514 | web | needs Rune check | todo |  |  | fix(web): persist workspace layout and chat draft across reload via localStorage (#514) |
| `45b3694f2` | 2026-08-02 | #513 | web | needs Rune check | todo |  |  | fix(web): reconnect terminal websocket on mobile AFK visibility return (#513) |
| `70b40e79c` | 2026-08-02 | #511 | acp | needs Rune check | todo |  |  | fix(acp): re-fill empty args/env/headers in MCP wire payload (#511) |
| `5861ad7d9` | 2026-08-02 | #508 | acp | in scope | todo |  |  | fix(acp): move desktop history out of WebView storage (#508) |
| `e3f4490d7` | 2026-08-01 | #503 | acp | needs Rune check | todo |  |  | fix(acp): compute actual diff lines instead of treating full file contents as changed (#503) |
| `a79ce5266` | 2026-08-01 | #502 | - | in scope | todo |  |  | fix: add first-prompt warmup to prevent ACP cold-start hang (#502) |
| `8eab9799f` | 2026-08-01 | #501 | web | needs Rune check | todo |  |  | fix(web): carry projectId in terminal spawn so web UI terminals run (#501) |
| `5b5227343` | 2026-08-01 | #500 | web | needs Rune check | todo |  |  | fix(web): stop infinite re-render loop in mobile chat shell (#500) |
| `67bd4ddd0` | 2026-08-01 | #489 | acp | needs Rune check | todo |  |  | fix(acp): remove agent chat bottom gap (#489) |
| `06bdd7d1a` | 2026-08-01 | #482 | workspace | needs Rune check | todo |  |  | fix(workspace): restore agent chat tabs (#482) |
| `136f897dd` | 2026-08-01 | #492 | web | needs Rune check | todo |  |  | fix(web): desktop subdir expansion + mobile last-folder persistence (#492) |
| `fcd812039` | 2026-07-31 | #487 | acp | needs Rune check | todo |  |  | fix(acp): reload configs during history restore (#487) |
| `3abdd9362` | 2026-07-31 | #486 | acp | needs Rune check | todo |  |  | fix(acp): surface close session failures (#486) |
| `30f57fc2f` | 2026-07-31 | #484 | acp | needs Rune check | todo |  |  | fix(acp): accept items-only attachment drops (#484) |
| `846ecfffc` | 2026-07-31 | #481 | acp | needs Rune check | todo |  |  | fix(acp): improve PlanPanel details (#481) |
| `7b2c45a63` | 2026-07-31 | #478 | acp | in scope | todo |  |  | fix(acp): keep web/remote ACP alive through proxies + dedup user\_prompt echo (#478) |
| `76b15dac4` | 2026-07-31 | #476 | acp | in scope | partial | Rune puts a plain setup error in the same category as React's ENOENT_PATTERN, TRANSPORT_PATTERN, AUTH_PATTERN and TIMEOUT_PATTERN, in React's order, so a missing API key or credential isn't a spawn failure (tested in Rune, against React's regexes). React's own code: covered by its vitest suite | `rune_and_react_put_a_setup_error_in_the_same_category`, `rune_and_react_agree_on_one_signal_among_decoys` in `apps/rune/crates/model/src/acp/setup_error_category_props_tests.rs` | fix(acp): recover Cursor/Pi provider setup with authenticate-before-session + sign-in banner (#476) |
| `145173d1f` | 2026-07-31 | #475 | acp | needs review | todo |  |  | fix(acp): bound live chat memory + render cost for long multi-session runs (#475) |
| `6bc7c70d0` | 2026-07-30 | #473 | acp | needs Rune check | todo |  |  | fix(acp): persist web/remote session across mobile idle/background (#473) |
| `cd68f9389` | 2026-07-30 | #472 | remote | in scope | todo |  |  | fix(remote): make tunnel reachability probe best-effort (non-blocking) (#472) |
| `3ada44b70` | 2026-07-30 | #471 | remote | in scope | todo |  |  | fix(remote): gate tunnel QR on edge reachability + clear stale URL on cloudflared exit (#471) |
| `c25c29f33` | 2026-07-30 | #470 | chat | needs Rune check | todo |  |  | fix(chat): remove UUID-path breadcrumb and plan-mode warning from chat top (#470) |
| `3a3730462` | 2026-07-30 | #467 | acp | needs Rune check | todo |  |  | fix(acp): deliver web tool calls on arrival (desktop parity) (#467) |
| `1d7a258bd` | 2026-07-30 | #466 | chat | needs Rune check | todo |  |  | fix(chat): keep live agent text inside the Working collapsible while live (#466) |
| `5002025d0` | 2026-07-30 | #465 | build | needs review | todo |  |  | fix(build): embed fresh dist-web by building it in beforeBuildCommand (#465) |
| `aa4740f4c` | 2026-07-30 | #462 | ci | needs Rune check | todo |  |  | fix(ci): resync ACP registry bundle and stabilize theme-picker test on CI (#462) |
| `f38875a20` | 2026-07-30 | #463 | acp | in scope | todo |  |  | fix(acp): recover crashed chat on retry instead of blanking (#463) |
| `1900ebd89` | 2026-07-29 | #458 | acp | in scope | todo |  |  | fix(acp): restore resumed chat controls and preload (#458) |
| `eaa8e0c52` | 2026-07-28 | #457 | macos | in scope | todo |  |  | fix(macos): harden distribution and restore Homebrew publication (#457) |
| `5393b42e4` | 2026-07-28 | #398 | linux | in scope | todo |  |  | fix(linux): correct browser webview boundaries and positioning using GTK overlays (#398) |
| `b5a0193a3` | 2026-07-28 | #455 | macos | needs review | todo |  |  | fix(macos): vendor OpenSSL for portable app bundles (#455) |
| `e1db7c93e` | 2026-07-28 | #454 | settings | needs Rune check | todo |  |  | fix(settings): auto-detect project env file (#454) |
| `6e18e50f9` | 2026-07-28 | #452 | explorer | in scope | todo |  |  | fix(explorer): prevent long file names from stretching sidebars (#452) |
| `ed02dd63e` | 2026-07-27 | #450 | web | in scope | todo |  |  | fix(web): enforce project-root boundary on fs\_api routes  (#450) |
| `276f6dbe9` | 2026-07-25 | #446 | pty | in scope | todo |  |  | fix(pty): kill child before joining reader on cleanup to stop exit leak (#390) (#446) |
| `33a69f101` | 2026-07-24 | #442 | - | needs Rune check | todo |  |  | fix: reset SSH session state on profile switch (#442) |
| `408866edc` | 2026-07-19 | #436 | acp | in scope | todo |  |  | fix(acp): evict closed-session transcripts to curb WebView2 memory growth (#436) |
| `9d1438dc9` | 2026-07-18 | #428 | acp | in scope | todo |  |  | fix(acp): harden Cursor todos, fences, and chat selection UX (#428) |
| `d843761da` | 2026-07-16 | #425 | terminal | needs Rune check | todo |  |  | fix(terminal): send newline (LF) on Shift+Enter instead of CR (#425) |
| `5e79a105d` | 2026-07-15 | #346 | worktree | needs Rune check | todo |  |  | fix(worktree): self-heal stale git-repo detection in reconciler (#346) |
| `0e51182a5` | 2026-07-14 | #423 | acp | in scope | todo |  |  | fix(acp): make chat-history continuation work after app restart (#423) |
| `9cba9ff70` | 2026-07-01 | #416 | acp | needs Rune check | todo |  |  | fix(acp): resolve live agent by config+cwd when reopening history after restart (#416) |
| `684bb7f63` | 2026-07-01 | #413 | acp | needs Rune check | todo |  |  | fix(acp): persist session index across app restarts (#403) (#413) |
| `5f1a03db7` | 2026-07-01 | #412 | acp | in scope | todo |  |  | fix(acp): wire mount-time prewarm into desktop + cache PATH probe (#412) |
| `cd5d91da1` | 2026-06-30 | #409 | acp | needs review | todo |  |  | fix(acp): scope async\_process\_force\_signal\_backend to non-Windows targets (#409) |
| `799756482` | 2026-06-30 | #408 | git | needs Rune check | todo |  |  | fix(git): include remote branches in status-bar branch picker search (#408) |
| `4792bc53d` | 2026-06-29 | #401 | acp | in scope | todo |  |  | fix(acp): resolve high CPU usage and thread spin loops on Linux (#401) |
| `83d3aac12` | 2026-06-21 | #391 | - | in scope | todo |  |  | fix: unblock shortcut recording (native menu accelerators + multi-modifier combos) (#391) |
| `a448d29d2` | 2026-06-21 | #392 | acp | in scope | todo |  |  | fix(acp): resolve bare agent command against merged PATH on non-Windows (#392) |
| `82a997b13` | 2026-06-20 | #389 | workspace | needs Rune check | todo |  |  | fix(workspace): auto-dismiss agent launcher overlay when opening other panels (#389) |
| `0a869e6c6` | 2026-06-18 | #381 | terminal | needs Rune check | todo |  |  | fix(terminal): wire pasteText to send bracketed paste markers directly to PTY (#381) |
| `55877a355` | 2026-06-17 | #335 | ui | needs Rune check | todo |  |  | fix(ui): align Explorer sidebar header typography with Projects (#335) |
| `6fabb2c15` | 2026-06-16 | #375 | ui | needs review | todo |  |  | fix(ui): consistent typography scale and left-panel density (#375) |
| `600d2061e` | 2026-06-16 | #371 | acp | needs Rune check | todo |  |  | fix(acp): surface agent error messages when session\_id is None (#371) |
| `a07ffc89a` | 2026-06-16 | #372 | file-explorer | needs Rune check | todo |  |  | fix(file-explorer): use theme primary color for SSH folder icons (#372) |
| `be696dfc8` | 2026-06-16 | #364 | file-explorer | in scope | partial | only a leading `\\?\` is rewritten; leading whitespace stays (tested). Streaming filename search via rg: P1.4 | `a_path_without_the_prefix_is_returned_as_is` in `src-tauri/src/path_validation/props_tests.rs` | fix(file-explorer): stream filename search via rg --files to fix 0-count regression (#364) |
| `8497923d5` | 2026-06-16 | #273 | browser | in scope | todo |  |  | fix(browser): escape double quotes, newlines, and Unicode separators in annotation JS injection (#273) |
| `d824fabc3` | 2026-06-16 | #274 | search | in scope | todo |  |  | fix(search): cap search query length to prevent resource exhaustion (#274) |
| `418ca1653` | 2026-06-15 | #352 | pty | in scope | todo |  |  | fix(pty): strip verbatim \\?\\ CWD prefix so cmd.exe starts in project (#352) |
| `3434f6ff1` | 2026-06-15 | #345 | desktop | needs Rune check | todo |  |  | fix(desktop): prevent external file drop from navigating the webview (#345) |
| `6a498a6e5` | 2026-06-15 | #295 | pty | in scope | todo |  |  | fix(pty): canonicalize CWD to resolve symlinks and reject invalid paths (#295) |
| `63e68fc7a` | 2026-06-14 | #347 | worktree | in scope | tested | a drive or UNC verbatim path whose plain spelling names the same folder is rewritten for git | `a_verbatim_path_with_a_plain_twin_is_rewritten` in `src-tauri/src/path_validation/props_tests.rs` | fix(worktree): strip verbatim \\?\\ path prefix so git accepts worktree paths (#347) |
| `dc6231ed6` | 2026-06-13 | #342 | chat | needs Rune check | todo |  |  | fix(chat): restore list-style-type for markdown ul/ol in agent chat (#342) |
| `622dfe18d` | 2026-06-13 | #344 | ui | in scope | todo |  |  | fix(ui): add global macOS titlebar zone aligned with Windows h-8 strip (#344) |
| `878d57eef` | 2026-06-08 | #324 | landing | skipped | landing (out of scope) |  |  | fix(landing): add more domain to CSP whitelist (#324) |
| `2391e4d2c` | 2026-06-06 | #317 | ui | needs Rune check | todo |  |  | fix(ui): compact macOS top titlebar strip (#317) |
| `b89b56212` | 2026-06-06 | #315 | acp | needs Rune check | todo |  |  | fix(acp): show slash command menu and reactivate history sessions (#315) |
| `bc5bc180c` | 2026-06-06 | #312 | acp | needs Rune check | todo |  |  | fix(acp): isolate agent processes per project cwd (#312) |
| `39ab564ec` | 2026-06-06 | #309 | pty | in scope | no property | orphan reaping was removed in b1f1440bb; the invariant "a live PTY ends only by kill, exit or shutdown" moves to P2.3 |  | fix(pty): protect open-project terminals from orphan reaping (#309) |
| `5cbac5f4e` | 2026-06-06 | #311 | acp | in scope | todo |  |  | fix(acp): hide agent console window on Windows and warm up agents (#311) |
| `a03d62d87` | 2026-06-05 | #303 | macos | in scope | todo |  |  | fix(macos): cmd+W closes active tab instead of entire window (#303) |
| `466d73af0` | 2026-06-04 | #293 | acp | needs Rune check | todo |  |  | fix(acp): don't wipe live transcript when reopening chat from history (#293) |
| `812459ebd` | 2026-06-04 | #292 | pty | in scope | todo |  |  | fix(pty): conPTY tree kill via Job Object on Windows (#281) (#292) |
| `08ca1a4a1` | 2026-06-04 | #276 | landing | skipped | landing (out of scope) |  |  | fix(landing): add missing src for CSP (#276) |
| `b0d6e5063` | 2026-06-04 | #280 | pty | in scope | partial | The refreshed PATH keeps the fresh segments first, then inherited ones not already present, trimmed, without empty segments, deduplicated (case-insensitively for `;`), and merging again changes nothing (tested in a harness of the production code and in CI). The spawn wiring and the Windows registry read: not covered | `a_refreshed_path_keeps_fresh_segments_first_without_repeats` in `src-tauri/src/pty/env_refresh/props_tests.rs` | fix(pty): refresh terminal PATH from OS at spawn (#275) (#280) |
| `52d60b65b` | 2026-06-04 | #278 | terminal | needs Rune check | todo |  |  | fix(terminal): trap Tab focus navigation for Shift+Tab passthrough (#278) |
| `84b4dbf12` | 2026-06-04 | #279 | terminal | needs Rune check | todo |  |  | fix(terminal): disable screenReaderMode to stop duplicate input (#267) (#279) |
| `8b0f82d53` | 2026-06-04 | #264 | a11y | needs Rune check | todo |  |  | fix(a11y): add explicit button type attributes to UI components (#264) |
| `76b4e543a` | 2026-06-03 | #245 | sidebar | needs Rune check | todo |  |  | fix(sidebar): restore project drag-to-reorder (#242) (#245) |
| `76bece8a7` | 2026-06-03 | #238 | git | needs Rune check | todo |  |  | fix(git): auto-refresh Git Changes pane on file save (#214) (#238) |
| `18119b7b9` | 2026-06-02 | #240 | git | needs Rune check | todo |  |  | fix(git): replace Git sidebar status letters with icons (#215) (#240) |
| `e34973992` | 2026-06-02 | #237 | editor | needs Rune check | todo |  |  | fix(editor): restore Ctrl+S save in markdown preview (#213) (#237) |
| `bc3865cb1` | 2026-06-02 | #241 | terminal | needs Rune check | todo |  |  | fix(terminal): clear sidebar activity indicator on tab unmount (#218) (#241) |
| `59d8a4e48` | 2026-06-02 | #239 | git | needs Rune check | todo |  |  | fix(git): restore staging controls after editor tab overlay (#217) (#239) |
| `0662a84a9` | 2026-06-02 | #204 | security | in scope | tested | an accepted search path is always the canonical form of an existing folder inside the canonical root; `..` is refused | `a_search_path_never_resolves_outside_the_project` in `src-tauri/src/path_validation/props_tests.rs` | fix(security): add path validation for file search operations (#204) |
| `585a29dbe` | 2026-06-01 | #223 | ci | skipped | CI only |  |  | fix(ci): deploy landing from its own dir so Pages bundles functions (#223) |
| `32d74a98a` | 2026-06-01 | #197 | security | in scope | todo |  |  | fix(security): add path validation to worktree commands (#197) |
| `9e4652387` | 2026-05-31 | #211 | security | needs review | todo |  |  | fix(security): resolve CodeQL alerts for v0.4.0 release (#211) |
| `8f2f99dfc` | 2026-05-31 | #206 | window | needs Rune check | todo |  |  | fix(window): restore window geometry in logical pixels to prevent off-screen windows (#206) |
| `8edea887b` | 2026-05-31 | #203 | sidebar | needs Rune check | todo |  |  | fix(sidebar): only expand worktrees via chevron (#203) |
| `1d39bf3a7` | 2026-05-31 | #198 | ssh | in scope | todo |  |  | fix(ssh): repair SSH connection status, DNS connect, keychain persistence, and host-key verification (#198) |
| `204243f95` | 2026-05-30 | #196 | security | in scope | todo |  |  | fix(security): add browser tab IPC caller validation (#196) |
| `b4e10a9b1` | 2026-05-30 | #191 | updater | needs review | todo |  |  | fix(updater): repair auto-update download/install flow with confirm-before-restart (#191) |
| `04f8b09d4` | 2026-05-30 | #189 | git | needs Rune check | todo |  |  | fix(git): align git tab height and remove panel gap (#189) |
| `bff1f28a7` | 2026-05-30 | #188 | worktree | in scope | todo |  |  | fix(worktree): run git from repo dir when removing worktree (#188) |
| `378c0319a` | 2026-05-30 | #140 | - | in scope | todo |  |  | fix: element selector annotation not working inside form tags (gh-127) (#140) |
| `d1b87551e` | 2026-05-30 | #167 | security | in scope | todo |  |  | fix(security): implement secure storage for project environment variables (#167) |
| `aa29789ab` | 2026-05-29 | #185 | terminal | needs Rune check | todo |  |  | fix(terminal): prevent grid collapse to 1-2 rows on minimize/restore (#185) |
| `7157253f3` | 2026-05-29 | #183 | worktree | in scope | todo |  |  | fix(worktree): suppress git console window flashing on Windows (#183) |
| `8cb83b09d` | 2026-05-29 | #182 | terminal | needs review | todo |  |  | fix(terminal): support clipboard image paste passthrough to CLI apps (#182) |
| `c2c252941` | 2026-05-28 | #174 | - | needs Rune check | todo |  |  | fix: prevent terminal spawn storm during hidden window bootstrap (#174) |
| `66d3dbdc7` | 2026-05-28 | #173 | terminal | needs Rune check | todo |  |  | fix(terminal): resolve terminal skew after minimize/restore (#173) |
| `49b9204ca` | 2026-05-28 | #172 | terminal | needs Rune check | todo |  |  | fix(terminal): move xterm container ref inside padding wrapper (#172) |
| `665360b53` | 2026-05-26 | #161 | tsconfig | needs review | todo |  |  | fix(tsconfig): use bundler moduleResolution in tsconfig.node.json (#161) |
| `0fefffb15` | 2026-05-26 | #164 | secrets | needs Rune check | todo |  |  | fix(secrets): redact persisted project env vars (#164) |
| `dc1a722e4` | 2026-05-24 | #157 | - | in scope | todo |  |  | fix: prevent explorer search from opening console window on Windows (#157) |
| `b825b0d0f` | 2026-05-24 | #158 | - | needs Rune check | todo |  |  | fix: resolve new project modal/browser layering and require root directory (#158) |
| `5bcb8c8ef` | 2026-05-19 | #156 | - | needs Rune check | todo |  |  | fix: prevent mermaid DOM leak on syntax error (#156) |
| `b8967b943` | 2026-05-18 |  | - | needs review | todo |  |  | fix: pin flatted@3.4.2 to resolve high-severity vulnerabilities (GHSA-25h7-pfq9-p65f, GHSA-rf6f-7fwh-wjgh) |
| `e96d16248` | 2026-05-18 | #151 | deps | needs review | todo |  |  | fix(deps): resolve vite 7.3.1 CVEs by overriding to 7.3.2 (#151) |
| `2a0d00941` | 2026-05-18 |  | deps | needs review | todo |  |  | fix(deps): override vitest nested vite to 7.3.2 (CVE-2026-39363, CVE-2026-39364) |
| `0b2251c57` | 2026-05-12 | #138 | - | needs Rune check | todo |  |  | fix: terminal shortcut passthrough — app shortcuts now fire from terminal focus (#138) |
| `967dea47f` | 2026-05-11 | #116 | - | needs review | todo |  |  | fix: visibility hidden for editor panels + window permissions (#116) |
| `ca87f8afd` | 2026-05-09 | #128 | - | needs Rune check | todo |  |  | fix: shortcuts work from terminal, editor, and browser focus (#128) |
| `adb8f3bae` | 2026-05-08 | #123 | signing | needs review | todo |  |  | fix(signing): update ed25519 public key for new key pair (#123) |
| `823ca28dc` | 2026-05-08 |  | signing | needs review | todo |  |  | fix(signing): update ed25519 public key for new key pair |
| `4e3593233` | 2026-05-08 | #119 | mermaid | needs Rune check | todo |  |  | fix(mermaid): text invisible due to DOMPurify stripping style &amp; foreignObject (#119) |
| `592ddeb06` | 2026-05-07 | #114 | macos | in scope | todo |  |  | fix(macos): platform-aware keyboard shortcuts, native traffic lights &amp; error resilience (#114) |
| `5597d2aec` | 2026-05-05 | #109 | - | needs review | todo |  |  | fix: terminal stability (#109) |
| `dd9357763` | 2026-05-01 |  | - | needs review | todo |  |  | fix: replace env var pubkey with hardcoded ed25519 public key |
| `d4e6e5491` | 2026-05-01 |  | updater | needs review | todo |  |  | fix(updater): recover from missing latest.json and harden CI pipeline |
| `361d30d67` | 2026-05-01 |  | - | needs review | todo |  |  | fix: editor store operation status, close guards, XSS sanitization |
| `b58d05833` | 2026-05-01 |  | - | needs Rune check | todo |  |  | fix: pasting, deletion, rename error handling, tab status, and test leaks |
| `aa189e319` | 2026-05-01 |  | ui | needs Rune check | todo |  |  | fix(ui): add split pane border via ResizableHandle bg-border |
| `001e40ed1` | 2026-04-28 |  | - | needs Rune check | todo |  |  | fix: explorer delete not working for folders and nested files |
| `83d0fcc02` | 2026-04-28 |  | MermaidBlock | needs Rune check | todo |  |  | fix(MermaidBlock): use ref callback for wheel listener so zoom works after BlockNote re-mounts DOM |
| `e06579257` | 2026-04-28 |  | MermaidBlock | needs Rune check | todo |  |  | fix(MermaidBlock): remove securityLevel:strict from mermaid.initialize to preserve inline styles; use biome comment for lint |
| `1c2c82d50` | 2026-04-28 |  | MermaidBlock | needs Rune check | todo |  |  | fix(MermaidBlock): remove DOMPurify to preserve mermaid SVG styles; trust mermaid's securityLevel: strict |
| `6e56237a1` | 2026-04-28 |  | - | needs Rune check | todo |  |  | fix: capture wheel events natively to prevent page scroll; remove willChange to fix zoom blur on mermaid charts |
| `7887e3c44` | 2026-04-28 |  | - | needs Rune check | todo |  |  | fix: add smooth scroll to BlockNote TOC heading navigation |
| `8fb07d8c8` | 2026-04-28 |  | - | needs Rune check | todo |  |  | fix: scroll heading to top instead of center on TOC click |
| `90da2a1ae` | 2026-04-28 |  | - | needs Rune check | todo |  |  | fix: TOC active indicator not updating on click |
| `3fbe984ae` | 2026-04-27 |  | layout | needs Rune check | todo |  |  | fix(layout): remove artificial 300ms timeout on terminal kill |
| `3ef79019b` | 2026-04-26 |  | - | needs Rune check | todo |  |  | fix: terminal padding gap blending and container color cohesion |
| `770640389` | 2026-04-25 | #81 | - | needs review | todo |  |  | fix: align tauri auto-update release flow (#81) |
| `90cdd0fe6` | 2026-04-25 | #80 | - | needs Rune check | todo |  |  | fix: terminal stream history continuity (#80) |
| `9fc535ab7` | 2026-03-12 | #76 | - | needs review | todo |  |  | fix: restore tab drag-and-drop pane splitting (#76) |
| `1ae289df8` | 2026-03-12 | #74 | - | needs Rune check | todo |  |  | fix: consolidate tab drag-and-drop to native HTML5 API (#74) |
| `6de0374a5` | 2026-03-11 | #71 | - | needs Rune check | todo |  |  | fix: terminal scrollback truncation on project switch (#71) |
| `58f273db7` | 2026-03-11 | #70 | - | in scope | no property | orphan reaping was removed in b1f1440bb; the invariant "a live PTY ends only by kill, exit or shutdown" moves to P2.3 |  | fix: terminal kill panic and preserve sessions across project switches (#70) |
| `80fe7057b` | 2026-03-10 | #69 | - | needs Rune check | todo |  |  | fix: persist workspace panel visibility across restarts (#69) |
| `e527ed75d` | 2026-03-09 | #67 | - | needs Rune check | todo |  |  | fix: persist context bar settings across restarts (#67) |
| `01eaba1bf` | 2026-03-09 | #65 | - | needs Rune check | todo |  |  | fix: preserve live terminal sessions (#65) |
| `5f0bc2293` | 2026-03-09 | #60 | - | in scope | todo |  |  | fix: shell selection not applying correct shell (#60) |
| `e80c38807` | 2026-03-08 |  | - | skipped | CI only |  |  | fix: use supported macOS x64 runner |
| `a81211dee` | 2026-02-21 | #34 | - | needs review | todo |  |  | fix: show dotfiles in project explorer (#34) |
| `3d0b7391b` | 2026-02-21 | #33 | - | needs review | todo |  |  | fix: resolve performance issues causing app lag and idle hangs (#33) |
| `6f7a8a2dc` | 2026-02-20 | #32 | changelog | needs review | todo |  |  | fix(changelog): prevent duplicate PR references in release notes (#32) |
| `449032311` | 2026-02-20 | #31 | - | needs review | todo |  |  | fix: use dashes in artifact names for auto-updater compatibility (#31) |
| `3f4404bee` | 2026-02-20 | #29 | - | needs review | todo |  |  | fix: preserve scroll position and resolve idle lag issues (#29) |
| `064c46d30` | 2026-02-17 | #22 | - | needs review | todo |  |  | fix: restore GitHub release updater detection and notification (#22) |
| `c0dd3bf03` | 2026-01-16 | #14 | - | needs review | todo |  |  | fix: update auto-updater repository configuration to gnoviawan/termul (#14) |
| `a3a25a66f` | 2026-01-15 | #11 | - | needs review | todo |  |  | fix: resolve CommonJS import error causing startup crash in v0.1.5 (#11) |
| `d586acfe2` | 2026-01-15 | #10 | - | needs review | todo |  |  | fix: prevent electron-builder from publishing during CI build (#10) |
| `d17cf5a35` | 2026-01-15 | #9 | - | needs review | todo |  |  | fix: resolve keyboard shortcuts and terminal zoom functionality (#9) |
| `60e0dd1a1` | 2026-01-14 | #7 | - | needs review | todo |  |  | fix: hide terminal tabs on non-workspace pages (#7) |
| `6ffe04650` | 2026-01-14 | #4 | - | skipped | CI only |  |  | fix: inject version from git tag into package.json during CD build (#4) |
| `83d7a6518` | 2026-01-13 |  | - | needs Rune check | todo |  |  | fix: resolve terminal ID mismatch causing stale git status bar data |
| `3b3b208fa` | 2026-01-13 |  | - | needs Rune check | todo |  |  | fix: resolve test mock failures (23 tests → 433 passing) |
| `48773d3b2` | 2026-01-13 |  | - | needs review | todo |  |  | fix: resolve all typecheck and lint errors |
