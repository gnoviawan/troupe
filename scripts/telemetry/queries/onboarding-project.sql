-- The last onboarding step. An install that repeats it counts once, as completed if it ever was.
SELECT
  if(completed > 0, 'picked a project', 'skipped') AS outcome,
  count() AS installs
FROM (
  SELECT distinct_id AS install, countIf(properties.outcome = 'completed') AS completed
  FROM events
  WHERE event = 'onboarding_step' AND properties.step = 'project'
    AND timestamp >= toStartOfDay(now()) - INTERVAL 89 DAY
  GROUP BY install
)
GROUP BY outcome
ORDER BY outcome
LIMIT 5
