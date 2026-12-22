-- An install that uses two agents counts for both, so the shares add up to more than 100.
-- The base is every install that sent a prompt or finished a turn in the last 28 finished UTC days.
SELECT agent, uniqExact(install) AS installs, round(100 * installs / any(active), 1) AS pct_of_active
FROM (
  SELECT install, arrayJoin(agents) AS agent, active
  FROM (
    SELECT install, agents, count() OVER () AS active
    FROM (
      SELECT
        distinct_id AS install,
        groupUniqArrayIf(
          assumeNotNull(toString(properties.agent)),
          event = 'agent_usage_daily' AND toInt(properties.turns) > 0
        ) AS agents
      FROM events
      WHERE event IN ('active_day', 'agent_usage_daily')
        AND timestamp >= toStartOfDay(now()) - INTERVAL 28 DAY AND timestamp < toStartOfDay(now())
      GROUP BY install
      HAVING countIf(event = 'active_day') > 0 OR notEmpty(agents)
    )
  )
)
GROUP BY agent
ORDER BY installs DESC, agent
LIMIT 50
