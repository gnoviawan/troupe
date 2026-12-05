# Administrator policy UI proof

Measured on this branch: both React and Rune pass the literal administrator-copy
checks for `off` and `view-only` in `settings.app-about`. All three steps captured.

| Policy | React checks | Rune checks | Maximum exact pixels | Maximum perceptual pixels | Matrix status |
| --- | --- | --- | --- | --- | --- |
| off | pass | pass | 317892 | 33304 | needs-review |
| view-only | pass | pass | 355310 | 56007 | needs-review |

Reproduce after building React and the Rune shell:

```sh
TROUPE_REMOTE_POLICY=off \
TROUPE_POLICY_SERVER_BIN=/path/to/seeder-compatible/troupe-server \
TROUPE_SERVER_BIN="$PWD/tools/parity/surfaces/policy-server.ts" \
TROUPE_RUNE_TROUPE_WEB=/path/to/web-troupe \
bun run parity:matrix --only settings.app-about --client rune-web --against react --out /tmp/policy-off
bun run parity settings.app-about --out /tmp/policy-off
```

Repeat with `TROUPE_REMOTE_POLICY=view-only` and another output directory.
The fixture advertises the chosen policy and effective write admission through
`/health`, while the backing server remains writable for the harness's setup
commands. This proves health-driven client UI, not host policy enforcement.
The existing November 29 server build was used: the newer CI server rejects the
harness's legacy seeding connection even with unrestricted policy. Direct runs
with restricted policy also correctly reject the setup write commands.

Remaining visual differences: Rune's existing experimental-client banner adds a
section and shifts the About layout; its form groups, spacing, text wrapping and
icons differ from React. These complete-page comparisons therefore remain
`needs-review`, not pixel-identical parity. QR contents depend on the disposable
server address and token. No human parity verdict is asserted.

Unresolved policy and timed retry are covered by Rune unit tests; this settled-page
fixture does not capture unresolved startup. See the PR for test output and CI.
