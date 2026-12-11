/**
 * Monotonic recovery generation counter bumped whenever the user completes an
 * explicit auth or policy recovery (accepted token submit, device enrollment or
 * approval authentication, or policy-off retry succeeding).
 *
 * Generation-scoped socket halts (revoked device, policy-off, host-key change)
 * compare against this counter so recovery re-enables connects without weakening
 * permanent protocol/identity halts.
 */
let generation = 0

export function getAuthRecoveryGeneration(): number {
  return generation
}

export function bumpAuthRecoveryGeneration(): number {
  generation += 1
  return generation
}

/** @internal Reset for tests. */
export function _resetAuthRecoveryGenerationForTesting(): void {
  generation = 0
}
