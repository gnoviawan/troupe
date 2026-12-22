-- Input, output and cache tokens. Thinking tokens are left out on purpose: Codex already counts them
-- in the output. The sum is a lower bound for Claude and Codex.
SELECT toStartOfWeek(day, 1) AS week, model, sum(tokens) AS tokens
FROM (
  SELECT
    toDate(timestamp) AS day,
    toString(properties.model) AS model,
    ifNull(toInt(properties.input_tokens), 0) + ifNull(toInt(properties.output_tokens), 0)
      + ifNull(toInt(properties.cache_tokens), 0) AS tokens
  FROM events
  WHERE event = 'agent_usage_daily' AND timestamp >= toStartOfWeek(now(), 1) - INTERVAL 12 WEEK
  LIMIT 1 BY uuid
)
GROUP BY week, model
HAVING tokens > 0
ORDER BY week, model
LIMIT 5000
