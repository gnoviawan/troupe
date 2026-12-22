-- The last 28 finished UTC days. turns_with_tokens_pct is the share of turns whose agent reported
-- tokens; at 0 the token columns say nothing about the agent. Thinking tokens are never added.
SELECT
  agent,
  model,
  uniqExact(install) AS installs,
  sum(turns) AS turns,
  sum(input) AS input_tokens,
  sum(output) AS output_tokens,
  sum(cache) AS cache_tokens,
  if(turns > 0, round(100 * sum(if(reported, turns_in_row, 0)) / turns, 1), NULL) AS turns_with_tokens_pct
FROM (
  SELECT
    distinct_id AS install,
    toString(properties.agent) AS agent,
    toString(properties.model) AS model,
    toInt(properties.turns) AS turns,
    turns AS turns_in_row,
    ifNull(toInt(properties.input_tokens), 0) AS input,
    ifNull(toInt(properties.output_tokens), 0) AS output,
    ifNull(toInt(properties.cache_tokens), 0) AS cache,
    toString(properties.tokens_reported) = 'true' AS reported
  FROM events
  WHERE event = 'agent_usage_daily'
    AND timestamp >= toStartOfDay(now()) - INTERVAL 28 DAY AND timestamp < toStartOfDay(now())
  LIMIT 1 BY uuid
)
GROUP BY agent, model
ORDER BY turns DESC, agent, model
LIMIT 500
