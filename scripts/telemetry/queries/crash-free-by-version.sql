-- Only a crash of the Troupe process itself counts, because app_started is about that process.
-- The base is installs that started a version with error reports on. A crash counts against a version
-- only when its install is in that base. All other crashed installs are in crashed_not_counted, and
-- crashes without a version are in the row "unknown".
SELECT
  version,
  countIf(reporting) AS reporting_installs,
  countIf(reporting AND crashes > 0) AS crashed_installs,
  if(
    reporting_installs > 0,
    round(100 * (reporting_installs - crashed_installs) / reporting_installs, 1),
    NULL
  ) AS crash_free_pct,
  countIf(NOT reporting AND crashes > 0) AS crashed_not_counted
FROM (
  SELECT
    distinct_id AS install,
    {{version}} AS version,
    countIf({{reports_on}}) > 0 AS reporting,
    countIf(event = '$exception' AND properties.client IS NULL AND {{is_panic}}) AS crashes
  FROM events
  WHERE event IN ('app_started', '$exception') AND timestamp >= toStartOfDay(now()) - INTERVAL 89 DAY
  GROUP BY install, version
)
GROUP BY version
HAVING reporting_installs > 0 OR crashed_not_counted > 0
ORDER BY {{version_order}} DESC, version
LIMIT 500
