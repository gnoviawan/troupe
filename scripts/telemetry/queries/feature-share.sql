-- The base is installs that sent a prompt in the last 28 days. Connect, devices, Crew and MCP count
-- when the install did it once at any time; the others when it did it in the last 28 days.
SELECT
  tupleElement(feature_row, 1) AS feature,
  tupleElement(feature_row, 2) AS installs,
  if(active > 0, round(100 * installs / active, 1), 0) AS pct_of_active
FROM (
  SELECT
    count() AS active,
    arrayJoin([
      ('Troupe Connect', countIf(connect > 0)),
      ('Paired device', countIf(devices > 0)),
      ('Crew', countIf(crew > 0)),
      ('MCP server', countIf(mcp > 0)),
      ('Automations', countIf(automations > 0)),
      ('Sub-agents', countIf(subagents > 0)),
      ('Terminals', countIf(terminals > 0))
    ]) AS feature_row
  FROM (
    SELECT
      distinct_id AS install,
      countIf(event IN ('connect_linked', 'install_owner_observed')) AS connect,
      countIf(event = 'device_paired') AS devices,
      countIf(event = 'crew_member_hired') AS crew,
      countIf(event = 'mcp_installed') AS mcp,
      countIf(event = 'automation_run' AND timestamp >= toStartOfDay(now()) - INTERVAL 27 DAY) AS automations,
      countIf(event = 'heartbeat' AND toInt(properties.subagents_7d) > 0 AND timestamp >= toStartOfDay(now()) - INTERVAL 27 DAY) AS subagents,
      countIf(event = 'heartbeat' AND toInt(properties.terminals_7d) > 0 AND timestamp >= toStartOfDay(now()) - INTERVAL 27 DAY) AS terminals
    FROM events
    WHERE event IN (
      'active_day', 'connect_linked', 'install_owner_observed', 'device_paired', 'crew_member_hired',
      'mcp_installed', 'automation_run', 'heartbeat'
    )
    GROUP BY install
    HAVING countIf(event = 'active_day' AND timestamp >= toStartOfDay(now()) - INTERVAL 27 DAY) > 0
  )
)
ORDER BY installs DESC, feature
LIMIT 10
