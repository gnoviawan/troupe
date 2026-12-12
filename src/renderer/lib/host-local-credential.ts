/**
 * The host-local credential a host launcher bootstraps in this tab's URL
 * fragment (`#hostLocalToken=`). Kept tab-local in sessionStorage and removed
 * from the address bar; ordinary bearer-authenticated browsers never receive
 * it, so `undefined` means this browser cannot run host-local admin routes
 * (`/server/tunnel`, `/server/remote-writes`).
 */
export function hostLocalCredential(): string | undefined {
  try {
    const fragment = new URLSearchParams(window.location.hash.slice(1))
    const supplied = fragment.get('hostLocalToken')
    if (supplied) {
      window.sessionStorage.setItem('troupe.hostLocalToken', supplied)
      fragment.delete('hostLocalToken')
      window.history.replaceState(
        null,
        '',
        window.location.pathname +
          window.location.search +
          (fragment.size ? `#${fragment.toString()}` : '')
      )
    }
    return supplied ?? window.sessionStorage.getItem('troupe.hostLocalToken') ?? undefined
  } catch {
    return undefined
  }
}

/** Header that carries [`hostLocalCredential`] to a host-local admin route. */
export const HOST_LOCAL_HEADER = 'x-troupe-host-local'
