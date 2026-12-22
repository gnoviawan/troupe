-- Distinct installs per week. One full disk sends one event per chat, so raw events would mislead.
SELECT
  toStartOfWeek(timestamp, 1) AS week,
  if(
    event = 'writer_unhealthy',
    concat('save failed, ', ifNull(toString(properties.reason), 'unknown')),
    concat('update failed, ', ifNull(toString(properties.stage), 'unknown'))
  ) AS failure,
  uniqExact(distinct_id) AS installs
FROM events
WHERE event IN ('writer_unhealthy', 'update_failed')
  AND timestamp >= toStartOfWeek(now(), 1) - INTERVAL 12 WEEK
GROUP BY week, failure
ORDER BY week, failure
LIMIT 500
