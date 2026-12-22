-- One row per client. spike is 1 when at least 3 installs crashed yesterday (UTC) and that is at least twice
-- as many as the day before. The alert fires on any row above 0.
SELECT
  client,
  uniqExactIf(distinct_id, toDate(timestamp) = toDate(now()) - 1) AS yesterday,
  uniqExactIf(distinct_id, toDate(timestamp) = toDate(now()) - 2) AS day_before,
  if(yesterday >= 3 AND yesterday >= 2 * day_before, 1, 0) AS spike
FROM (
  SELECT distinct_id, timestamp, ifNull(toString(properties.client), 'host') AS client
  FROM events
  WHERE event = '$exception' AND timestamp >= toStartOfDay(now()) - INTERVAL 2 DAY
    AND JSONExtractString(ifNull(toString(properties.$exception_list), ''), 1, 'type') = 'panic'
)
GROUP BY client
ORDER BY spike DESC, yesterday DESC, client
LIMIT 50
