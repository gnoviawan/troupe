/** How the browser came to this page. Undefined where it does not tell. */
export function pageLoadType(): NavigationTimingType | undefined {
  const [load] = (performance.getEntriesByType?.('navigation') ??
    []) as PerformanceNavigationTiming[]
  return load?.type
}
