import { signHmacSha256Hex } from './crypto'
import type { ConnectConfig } from './types'

/**
 * The pseudonymous id that joins a Connect account's telemetry with its
 * hosts' installs. GitHub user ids are small integers, so a plain hash could
 * be reversed by enumerating them; the HMAC key never leaves Connect.
 * Rotating OWNER_HASH_SECRET splits every person in two, so it never rotates.
 */
export type OwnerHash = string & { readonly __brand: 'OwnerHash' }

export async function ownerHash(secret: string, githubUserId: number): Promise<OwnerHash> {
  return (await signHmacSha256Hex(secret, String(githubUserId))) as OwnerHash
}

/** `null` when this deployment has no owner hash secret. */
export async function ownerHashFor(
  config: Pick<ConnectConfig, 'ownerHashSecret'>,
  githubUserId: number
): Promise<OwnerHash | null> {
  return config.ownerHashSecret ? ownerHash(config.ownerHashSecret, githubUserId) : null
}
