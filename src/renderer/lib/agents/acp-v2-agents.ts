/** `agents` is the stored `acpV2Agents`, which another version may have broken. */
export function usesAcpV2(agents: unknown, configId: string): boolean {
  return Array.isArray(agents) && agents.includes(configId)
}

/** `agents` with ACP v2 on or off for `configId`. */
export function withAcpV2(agents: unknown, configId: string, on: boolean): string[] {
  const others = Array.isArray(agents) ? agents.filter((agent) => agent !== configId) : []
  return on ? [...others, configId] : others
}
