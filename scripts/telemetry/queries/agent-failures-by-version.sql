-- The same base as the crash-free table: installs that started this version with error reports on.
-- Failures on other installs are in failed_not_counted.
SELECT
  version,
  agent,
  any(base) AS reporting_installs,
  countIf(reporting) AS failed_installs,
  if(reporting_installs > 0, round(100 * failed_installs / reporting_installs, 1), NULL) AS failed_pct,
  countIf(NOT reporting) AS failed_not_counted
FROM (
  SELECT version, reporting, base, arrayJoin(failed_agents) AS agent
  FROM (
    SELECT version, reporting, failed_agents, sum(if(reporting, 1, 0)) OVER (PARTITION BY version) AS base
    FROM (
      SELECT
        distinct_id AS install,
        {{version}} AS version,
        countIf({{reports_on}}) > 0 AS reporting,
        groupUniqArrayIf(ifNull(toString(properties.agent), 'unknown'), event = 'agent_failed') AS failed_agents
      FROM events
      WHERE event IN ('app_started', 'agent_failed') AND timestamp >= toStartOfDay(now()) - INTERVAL 89 DAY
      GROUP BY install, version
    )
  )
)
GROUP BY version, agent
ORDER BY {{version_order}} DESC, version, failed_installs DESC, failed_not_counted DESC, agent
LIMIT 500
