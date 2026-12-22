-- By the week an install was first seen. An install that turns usage stats off twice counts once.
SELECT
  toStartOfWeek(first_seen, 1) AS cohort_week,
  count() AS installs,
  countIf(opt_outs > 0) AS opted_out,
  round(100 * opted_out / installs, 1) AS opted_out_pct
FROM (
  SELECT
    distinct_id AS install,
    minIf(timestamp, event = 'install_first_seen') AS first_seen,
    countIf(event = 'telemetry_opted_out') AS opt_outs
  FROM events
  WHERE event IN ('install_first_seen', 'telemetry_opted_out')
  GROUP BY install
  HAVING countIf(event = 'install_first_seen') > 0
)
WHERE first_seen >= toStartOfWeek(now(), 1) - INTERVAL 25 WEEK
GROUP BY cohort_week
ORDER BY cohort_week
LIMIT 100
