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
      "timestamp": "<ISO 8601 with a time zone>",
      "properties": { "os": "linux" }
    }
  ]
}
```

A batch holds 1 to 50 events. Each `distinct_id` gets 120 events per minute, and each client IP gets 600. An IPv6 client counts by its /64 prefix, since one host usually holds a whole /64. The Worker reads the IP from `CF-Connecting-IP` only as the limiter key and never logs or forwards it. Success returns `200 {"status":1}`. A rejection returns `{"error":"<code>"}`, plus `"index"` for the first bad event. A 429 also carries `Retry-After: 60`.

| Status | Code |
| --- | --- |
| 400 | `invalid_json`, `invalid_shape`, `empty_batch`, `batch_too_large`, `unknown_event`, `unknown_property`, `invalid_property`, `string_too_long`, `property_too_large`, `timestamp_out_of_range` |
| 404 | `not_found` |
| 405 | `method_not_allowed` |
| 413 | `body_too_large` |
| 429 | `rate_limited` |
| 502 | `upstream_error` |
| 503 | `posthog_key_missing` |

A batch is all or nothing. One bad event rejects the whole batch, and the response names that event's `index`. Nothing from a rejected batch reaches PostHog. Hosts drop a batch on any 4xx, 429 included, and never retry it. They retry a 5xx later. Since a newer host can emit an event this Worker does not know yet, deploy the Worker with the new catalog before any host release that emits the event. Otherwise every batch holding the new event, daily pings included, is dropped.

CORS is not access control. It only lets the landing site read responses in a browser. Any client can post to the endpoint, so the catalog, the limits and the PostHog billing cap are what bound abuse.

## Catalog

`src/catalog.json` is the allowlist. It maps each event name to its allowed property keys, and each key to one type:

- `"string"`: at most 512 characters.
- `"slug"`: 1 to 40 characters from lowercase `a-z`, `0-9`, `_` and `-`. It cannot hold an email, a dotted hostname, a path or a URL. The landing site's `utm_source` and `utm_campaign` use it.
- `"semver"`: a release version like `0.7.0` or `1.0.0-rc.2`. Build metadata and free-form prerelease tags are rejected.
- `"hex64"`: 64 lowercase hex characters, such as the Connect owner hash.
- `"integer"`, `"number"`, `"boolean"`.
- An array of strings: the value must be one of them.
- `"exception_list"`: a PostHog `$exception_list` of 1 to 4 exceptions. Each has a `type` and `value`, an optional `mechanism` (`handled`, `synthetic`) and an optional `raw` stack trace of 1 to 50 frames. A frame has `platform` `custom`, `native` or `web:javascript`, `lang` `rust` or `javascript`, a `function`, and optional `filename`, `lineno`, `colno`, `resolved`, `in_app`, `instruction_addr` (a lower-case hex address such as `0x5939a3fc13b5`) and `chunk_id` (`assets/<name>.js`). PostHog looks a `native` frame up by its address and a `web:javascript` frame up by its chunk ID in the uploaded debug symbols; a `custom` frame is shown as sent. Any other key at any level is `invalid_property`, every string is capped at 512 characters, and a list over 64 KiB of JSON is `property_too_large`.
- `"debug_images"`: a PostHog `$debug_images` list with exactly one entry, the program that crashed. The entry has `debug_id` (a GUID, lower case for ELF and upper case for Mach-O), `image_addr` (hex) and `image_size` (bytes), and nothing else. A path, a second image or any other key is `invalid_property`.
- `{ "list": [...] }`: a comma-separated string whose every item is one of the listed values. An empty string is an empty list.

`version`, `os` and `surface` on the health events (`$exception`, `agent_failed`, `writer_unhealthy`, `update_failed`, `app_started`, `chat_opens_daily`) describe the program that failed or was measured, with the types of `daily_ping`. A host leaves out the ones it does not know.

Properties are optional. Any event, key or `$` property missing from the catalog is rejected. The host telemetry module generates this file from its Rust event catalog.

Every event needs a `timestamp` in strict ISO 8601 with a time zone, between 30 days before and 1 day after the Worker's clock. Outside that window the batch gets `timestamp_out_of_range`. The Worker forwards it in UTC. `uuid` must be a UUID. `distinct_id` must be a UUID, except in the events Troupe Connect sends (`OWNER_KEYED_EVENTS` in `src/validate.ts`), where it must be a 64-character lowercase hex owner hash. Both are lowercased, so letter case never splits one install or one event. PostHog deduplicates a retried event by its `uuid` and timestamp, so a host resends an event with both unchanged.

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

`scripts/smoke.ts` checks the rejection, CORS and rate-limit paths against any base URL, and posts one event twice for the dedupe check in PostHog. Pass `--no-key` against a Worker without the secret. Pass `--ip-limit` to run only the per-IP limit lane, at least a minute after any other traffic from the same IP. `scripts/latency.ts` compares the Worker hop with a direct PostHog post and fails over 150 ms of added p95.

## Deploy

The operator deploys. Before the first deploy, do two things in the PostHog project. Turn on "Discard client IP data": the Worker never forwards the client IP, but PostHog would otherwise store the Worker's own egress IP. Set a billing cap: the limits are per install and per IP, so a caller with many IPs can still send events PostHog bills for. Workers invocation logs are off in `wrangler.toml` because they record request headers, including the client IP. Set the secret once per environment, then deploy:

```sh
bunx wrangler secret put POSTHOG_PROJECT_KEY --env staging
bunx wrangler deploy --env staging
```
