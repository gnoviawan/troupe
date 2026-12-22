-- Distinct installs per kind of failure. Troupe starts the saved agent before anyone opens a chat and
-- again with the chat, so one broken agent can send many events.
SELECT
  ifNull(toString(properties.agent), 'unknown') AS agent,
  ifNull(toString(properties.stage), 'unknown') AS stage,
  ifNull(toString(properties.class), 'unknown') AS class,
  uniqExact(distinct_id) AS installs
FROM events
WHERE event = 'agent_failed' AND timestamp >= toStartOfDay(now()) - INTERVAL 27 DAY
GROUP BY agent, stage, class
ORDER BY installs DESC, agent, stage, class
LIMIT 100
