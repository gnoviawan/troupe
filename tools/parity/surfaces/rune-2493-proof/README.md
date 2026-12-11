# Sub-agent panel and start screen proof (#2493)

Measured on this branch with `tools/parity/lanes/subagents.ts`, against one seeded world:
React from `bun run build:web` on this checkout, and Rune from the `troupe-web` bundle CI
built for this PR's head (41655b71). The server was the `troupe-server-rune-web` build from
`dev`. Each `*-pair.png` shows React on the left and Rune on the right.

| Step | What it shows | React | Rune |
| --- | --- | --- | --- |
| 1-start | The start screen: "What should we do in alpha?" over the centred composer and its foot row | pass | pass |
| 2-rows | After `matrix subagent`: the ended group "2 subagents · 2 done · 1m 00s" opened to its two rows | pass | pass |
| 3-panel | The first row's panel: "Subagent of this chat · 1 of 2", Explore the router, Done · 1m 00s, "You can't message it." and Back to chat | pass | pass |
| 4-second | The second row's panel: "2 of 2", Write the router tests | pass | pass |

Reproduce:

```sh
bun run build:web
TROUPE_RUNE_TROUPE_WEB=/path/to/web-troupe \
bun tools/parity/lanes/subagents.ts --server-bin /path/to/troupe-server --root /tmp/subagents
```

Remaining differences, and why:

- Rune's sub-agent rows show "✓ Done"; React's show only the check. Rune's status label
  comes from the shared `status_label` it uses in the panel too. Left for a follow-up.
- The panel header sits a few pixels higher in Rune and its title row is tighter.
- The rows are captured after the scripted run ends, not while the sub-agents run. While
  sub-agents run, the Rune web client's CPU canvas stops repainting and its accessibility
  mirror lags behind it. The same happens with `dev`'s own `troupe-web` bundle, so this PR
  did not cause it. It is filed as its own issue. For the same reason, the lane presses the
  folded group in Rune at its painted point when the mirror has not caught up.
