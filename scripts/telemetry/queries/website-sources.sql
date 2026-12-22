-- Every page load has a new ID, so these are page loads and clicks. They are never visitors, and
-- nothing joins them to installs.
SELECT
  ifNull(toString(properties.utm_source), 'none') AS utm_source,
  ifNull(toString(properties.utm_campaign), 'none') AS utm_campaign,
  uniqExactIf(uuid, event = 'landing_viewed') AS page_loads,
  uniqExactIf(uuid, event = 'download_clicked') AS download_clicks
FROM events
WHERE event IN ('landing_viewed', 'download_clicked') AND timestamp >= toStartOfDay(now()) - INTERVAL 27 DAY
GROUP BY utm_source, utm_campaign
ORDER BY page_loads DESC, download_clicks DESC, utm_source, utm_campaign
LIMIT 50
