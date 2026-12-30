# Proof: tool-call rows stay inside the Rune chat column

`before-after.png` draws three tool calls with `ui::chat::tool_call::card` in a 640 pt column (the
bordered box), headless on Vulkan lavapipe with `--snap`, at 2x. Top: `dev` at d44d0d0. Bottom:
this branch.

- **Running command.** Before, the shimmering "Running …" label never truncated and ran past the
  column to the window edge (the bug in the report). After, it cuts with "…" like a settled row.
- **Open result.** Before, the result's box ran 16 pt past the column: the detail column was
  `w_full()` plus a 16 pt left margin. After, it stretches to what the margin leaves.

The scratch example that drew the frames is not committed; the unit tests in
`crates/ui/src/base/shimmer_text_tests.rs` and `crates/ui/src/chat/tool_call_tests.rs` assert the
same rects and fail on `dev`.
