-- Turns that agents finished, Troupe's own wake-up turns after a delegated task included.
-- A turn counts under the model that did the main work, so a helper model can have 0 turns.
-- LIMIT 1 BY uuid drops a report that a host sent twice.
SELECT toStartOfWeek(day, 1) AS week, agent, sum(turns) AS turns
FROM (
  SELECT toDate(timestamp) AS day, toString(properties.agent) AS agent, toInt(properties.turns) AS turns
  FROM events
  WHERE event = 'agent_usage_daily' AND timestamp >= toStartOfWeek(now(), 1) - INTERVAL 12 WEEK
  LIMIT 1 BY uuid
)
GROUP BY week, agent
HAVING turns > 0
ORDER BY week, agent
LIMIT 5000
