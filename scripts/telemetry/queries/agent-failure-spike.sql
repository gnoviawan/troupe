-- One row per agent. spike is 1 when at least 3 installs had a failure of this agent yesterday (UTC) and that is at least twice
-- as many as the day before. The alert fires on any row above 0.
SELECT
  agent,
  uniqExactIf(distinct_id, toDate(timestamp) = toDate(now()) - 1) AS yesterday,
  uniqExactIf(distinct_id, toDate(timestamp) = toDate(now()) - 2) AS day_before,
  if(yesterday >= 3 AND yesterday >= 2 * day_before, 1, 0) AS spike
FROM (
  SELECT distinct_id, timestamp, ifNull(toString(properties.agent), 'unknown') AS agent
  FROM events
  WHERE event = 'agent_failed' AND timestamp >= toStartOfDay(now()) - INTERVAL 2 DAY
)
GROUP BY agent
ORDER BY spike DESC, yesterday DESC, agent
LIMIT 50
