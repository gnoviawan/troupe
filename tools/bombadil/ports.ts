/** Shared safety boundary for runner and standalone seeding. */
export function validatePort(port: number): void {
  if (!Number.isInteger(port) || port < 8190 || port > 8199) {
    throw new Error(`refusing port ${port}: test servers may use ports 8190-8199 only`)
  }
}
