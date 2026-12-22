-- An install is active on a day when it sent active_day, its first prompt of that UTC day.
-- Each active day counts towards the 30 days that end on or after it, so the last value is today's.
SELECT
  day,
  uniqExactIf(install, age = 0) AS active_today,
  uniqExactIf(install, age < 7) AS active_7_days,
  uniqExact(install) AS active_30_days
FROM (
  SELECT distinct_id AS install, toDate(timestamp) + age AS day, age
  FROM (
    SELECT distinct_id, timestamp, arrayJoin(range(0, 30)) AS age
    FROM events
    WHERE event = 'active_day' AND timestamp >= toStartOfDay(now()) - INTERVAL 120 DAY
  )
)
WHERE day <= toDate(now()) AND day > toDate(now()) - 90
GROUP BY day
ORDER BY day
LIMIT 100
