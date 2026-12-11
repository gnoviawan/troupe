/**
 * Logged wrappers for {@link DeviceAuth} credential-store updates made from
 * socket handshakes. IndexedDB can abort the write; the failure is logged
 * (never the credential). `DeviceAuth` retries a failed enrollment write on
 * the next handshake, and a stale credential left by a failed removal is
 * refused again by the host, so the handshake result stands either way.
 */
import type { DeviceAuth } from './device-auth'
import { logFrontendError } from './log-api'

type EnrollmentReply = { credential?: string; device?: { id?: unknown } }

function storageFailure(source: string, action: string, err: unknown): void {
  const name = err instanceof Error || err instanceof DOMException ? err.name : typeof err
  void logFrontendError({
    level: 'warn',
    source,
    message: `Device credential ${action} failed (${name})`
  })
}

/** Record an enrollment reply; never rejects. */
export async function recordDeviceEnrollment(
  auth: Pick<DeviceAuth, 'enrolled'>,
  reply: EnrollmentReply,
  source: string
): Promise<void> {
  try {
    await auth.enrolled(reply)
  } catch (err) {
    storageFailure(source, 'write', err)
  }
}

/** Record a device refusal; never rejects. */
export async function recordDeviceRefusal(
  auth: Pick<DeviceAuth, 'refused'>,
  code: string,
  source: string
): Promise<void> {
  try {
    await auth.refused(code)
  } catch (err) {
    storageFailure(source, 'removal', err)
  }
}
