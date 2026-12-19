// Runs the CI checks with a bounded number in flight, so the local and CI
// runs stay inside the machine's memory budget: the three typechecks, Biome
// and both Vite builds are memory-heavy, and starting all of them at once
// makes a 12 GB laptop swap or get OOM-killed.
//   runChecksWithLimit(checks, names, limit, runner)
export type CheckResult = { name: string; ok: boolean; ms: number; output: string }
export type CheckRunner = (name: string, command: string) => Promise<CheckResult>

/**
 * Run every named check with at most `limit` of them in flight.
 *
 * - The results come back in the requested order, whatever order they finish
 *   in, so the report reads the same as before.
 * - Every check runs, even when one of them fails: a failing check is a
 *   result, not a reason to skip the rest.
 * - A runner that throws becomes a failed result instead of taking the whole
 *   run down.
 */
export async function runChecksWithLimit(
  checks: Record<string, string>,
  names: string[],
  limit: number,
  runner: CheckRunner
): Promise<CheckResult[]> {
  const bounded = Math.max(1, Math.floor(limit))
  const results = new Array<CheckResult>(names.length)
  let next = 0

  const worker = async (): Promise<void> => {
    while (true) {
      const index = next++
      if (index >= names.length) return
      const name = names[index]
      try {
        results[index] = await runner(name, checks[name])
      } catch (error) {
        results[index] = {
          name,
          ok: false,
          ms: 0,
          output: `check runner failed: ${error instanceof Error ? error.message : String(error)}`
        }
      }
    }
  }

  const workers = Array.from({ length: Math.min(bounded, names.length) }, () => worker())
  await Promise.all(workers)
  return results
}
