-- Distinct installs. A crash is a panic, an error is a script error in a React client. The version is
-- that of the program that failed, and host is the Troupe process itself.
SELECT
  version,
  program,
  uniqExactIf(install, panicked) AS crashed_installs,
  uniqExactIf(install, NOT panicked) AS error_installs,
  max(day) AS last_seen
FROM (
  SELECT
    distinct_id AS install,
    {{version}} AS version,
    ifNull(toString(properties.client), 'host') AS program,
    {{is_panic}} AS panicked,
    toDate(timestamp) AS day
  FROM events
  WHERE event = '$exception' AND timestamp >= toStartOfDay(now()) - INTERVAL 89 DAY
)
GROUP BY version, program
ORDER BY {{version_order}} DESC, version, crashed_installs DESC, error_installs DESC, program
LIMIT 500
