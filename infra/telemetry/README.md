# Telemetry ingest Worker

`troupe-telemetry` receives telemetry batches from Troupe hosts and the landing site, checks each event against `src/catalog.json`, and forwards the accepted events to PostHog Cloud EU. Clients never hold the PostHog key, and the Worker never forwards the client IP.

## Endpoint

`POST /batch` on `t.usetroupe.dev` (staging: `t-dev.usetroupe.dev`). The body is at most 256 KB:

```json
{
  "batch": [
    {
      "event": "daily_ping",
      "distinct_id": "<install id, UUID>",
      "uuid": "<event id, UUID>",
      "timestamp": "<optional ISO 8601>",
      "properties": { "os": "linux" }
    }
  ]
}
```

A batch holds 1 to 50 events. Each `distinct_id` gets 120 events per minute. Success returns `200 {"status":1}`. A rejection returns `{"error":"<code>"}`, plus `"index"` for the first bad event:

| Status | Code |
| --- | --- |
| 400 | `invalid_json`, `invalid_shape`, `empty_batch`, `batch_too_large`, `unknown_event`, `unknown_property`, `invalid_property`, `string_too_long` |
| 404 | `not_found` |
| 405 | `method_not_allowed` |
| 413 | `body_too_large` |
| 429 | `rate_limited` |
| 502 | `upstream_error` |
| 503 | `posthog_key_missing` |

## Catalog

`src/catalog.json` is the allowlist. It maps each event name to its allowed property keys, and each key to one type:

- `"string"`: at most 512 characters.
- `"semver"`: a release version like `0.7.0` or `1.0.0-rc.2`. Build metadata and free-form prerelease tags are rejected.
- `"integer"`, `"number"`, `"boolean"`.
- An array of strings: the value must be one of them.

Properties are optional. Any event, key or `$` property missing from the catalog is rejected. A `timestamp` must be strict ISO 8601 with a time zone and is forwarded in UTC. The host telemetry module generates this file from its Rust event catalog.

On the way out the Worker sets `$geoip_country_code` from Cloudflare's country (dropping the `XX` and `T1` markers), `$geoip_disable: true` so PostHog does not geolocate the Worker, and `$process_person_profile: false` so no person profile is created.

## Develop

```sh
bun install --ignore-scripts
bun test
bun run typecheck
echo 'POSTHOG_PROJECT_KEY=phc_...' > .dev.vars
bun run dev
bun scripts/smoke.ts http://127.0.0.1:8787
```

`scripts/smoke.ts` checks the rejection, CORS and rate-limit paths against any base URL. Pass `--no-key` against a Worker without the secret. `scripts/latency.ts` compares the Worker hop with a direct PostHog post and fails over 150 ms of added p95.

## Deploy

The operator deploys. Turn on "Discard client IP data" in the PostHog project first: the Worker never forwards the client IP, but PostHog would otherwise store the Worker's own egress IP. Workers invocation logs are off in `wrangler.toml` because they record request headers, including the client IP. Set the secret once per environment, then deploy:

```sh
bunx wrangler secret put POSTHOG_PROJECT_KEY --env staging
bunx wrangler deploy --env staging
```
