# PR proof: MCP icons in the Connectors menu

React is on the left. Rune is on the right.

The Rune web build used for this frame also had a local copy of the pairing
fix `25bae9036` (`platform: "web"` when the wasm OS name is empty). That
commit is not in this PR. Without it the host answers `PAIRING_INVALID_DEVICE`.

The seeded world has no MCP server, so both clients show the empty menu:
"No connectors yet", Manage MCP servers, and the three sample logos on the
button. A resolved server icon is not in this frame. The client tests cover
the request, the name match, and the letter tile versus the GitHub mark.
