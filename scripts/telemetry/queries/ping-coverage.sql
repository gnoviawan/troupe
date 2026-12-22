-- The ping runs on more computers than usage stats do, so the distance between the two lines is what
-- the usage charts cannot see. A server that runs for days sends a ping but no usage event on a day
-- without use, so the distance also holds idle computers.
SELECT
  toDate(timestamp) AS day,
  uniqExactIf(uuid, event = 'daily_ping') AS pings,
  uniqExactIf(distinct_id, event != 'daily_ping') AS installs_with_usage_events
FROM events
WHERE event IN ('daily_ping', 'app_started', 'active_day', 'chat_started', 'chat_opened', 'automation_run')
  AND timestamp >= toStartOfDay(now()) - INTERVAL 89 DAY
GROUP BY day
ORDER BY day
LIMIT 100
