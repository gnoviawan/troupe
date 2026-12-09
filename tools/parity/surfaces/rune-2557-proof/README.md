# PR #2564 proof: `row().flex_wrap()` on chip rows

React is on the left. Rune is on the right.

The Rune web build used for these frames also had the local pairing fix from
`25bae9036` (`platform: "web"` when the wasm OS name is empty). That commit is
not in this PR. Without it the host answers `PAIRING_INVALID_DEVICE` and Rune
never reaches the shell. The pairing change does not draw these rows.

| File | What it shows |
| --- | --- |
| `matrix-troupe-mcp-pair.png` | `settings.app-troupe-mcp` step `c-page` from `bun run parity:matrix --only settings.app-troupe-mcp --client rune-web --against react`. 1280x800. Both clients paint "Works with" and the app chips. Status `needs-review`: last step 26.7% exact / 2.63% perceptual. Text checks passed 7/7 on both. |
| `narrow-troupe-mcp-pair.png` | The same page at 900x900, so the chip row is narrower than one line. Both clients wrap "and any MCP app" onto the next line. |
