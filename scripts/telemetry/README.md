# Telemetry scripts

These scripts define Troupe's PostHog dashboards, fill them with GitHub download counts, and check them against test data. What Troupe sends is on the [public telemetry page](../../website-docs/content/docs/telemetry.mdx). The ingest Worker is in [`infra/telemetry`](../../infra/telemetry/README.md).

## Dashboards

`insights.ts` lists four dashboards, their insights and two alerts. Each insight has a query in `queries/<key>.sql`, the question it answers, and its known bias. PostHog shows the question and the bias as the description.

```sh
bun scripts/telemetry/dashboards.ts --project <PostHog project ID>          # print the plan
bun scripts/telemetry/dashboards.ts --project <PostHog project ID> --apply  # write it
```

- The keys come from `/root/.config/troupe-telemetry/posthog.env`: `POSTHOG_PERSONAL_API_KEY`, plus `POSTHOG_STAGING_KEY` or, with `--target production`, `POSTHOG_PROD_KEY`. The script stops when the project's own key is not the one for the target.
- `--apply` needs the scopes `dashboard:write`, `insight:write` and `alert:write`. The script checks them before the first write.
- The project must use the time zone UTC, because Troupe's days are UTC days.
- The script finds its objects by a tag, such as `troupe-telemetry:insight:retention`. A new name or query typed in PostHog is set back on the next run. Objects without the tag are never touched. Nothing is ever deleted: an insight that is removed here shows as `left alone`, and you delete it in PostHog.
- Alerts are created turned off and without recipients. Turn them on in PostHog. A later run keeps your choice and your recipients.

To add an insight, add an entry to `insights.ts`, a query, and expected rows to `seed-staging.ts`. A test fails when a query names an event, a property or a value that `infra/telemetry/src/catalog.json` does not have. An expression that several queries share, such as `{{version}}`, is in `fragments.ts`, and so are the property names that say which build an event is about.

## GitHub downloads

```sh
bun scripts/telemetry/github-downloads.ts --project <PostHog project ID> --apply
```

This reads the public release list and stores one `github_release_downloads` event per stable release and platform. Run it once a week. A second run on the same UTC day adds nothing. This event is about releases, not about people, and only this script sends it, so it is not in the public catalog.

## Check the numbers

```sh
bun scripts/telemetry/seed-staging.ts --project <staging project ID> --apply  # send the test data once
bun scripts/telemetry/seed-staging.ts --project <staging project ID> --check  # compare every insight
```

The test data goes to staging only and carries the property `troupe_seed`. `--check` runs each shipped query on that data, as of the moment the data was written for, and compares the rows with values worked out by hand. PostHog can need several minutes before all events show up.

## What the data cannot say

- How stable a release is for everyone. The crash-free rate covers only installs that turned error reports on, which is a small group that chose itself. It counts every panic in the host, also one that Troupe survives, and leaves out browser pages and the Rune desktop app.
- That a release does not start at all. An install that cannot start sends no `app_started`, so it is not in the rate.
- Whether error reports were on between two starts. `app_started` says it for that start only. A crash without such a start on the same version shows as `crashed_not_counted`.
- The version of every event. Builds from before the field, some old crash files, and web pages that the host did not serve or that the browser restored from its own copy send none. Those rows show as `unknown`.
- Which nightly build is bad. All builds of one nightly version send the same text, such as `0.8.0-nightly`.
- Users of the daily ping. Each ping has a new random ID.
- Website visitors, or which campaign led to an install. Each page load has a new ID and none reaches the app.
- Who left setup before the notice, and who said no in the notice. Neither sends anything.
- The full token use of Claude and Codex. Some sub-agent tokens never reach Troupe.
