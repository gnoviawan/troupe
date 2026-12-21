package dev.usetroupe.android.session

import dev.usetroupe.android.core.data.session.ChangesRefusalKind
import dev.usetroupe.android.core.model.DeviceAccess
import dev.usetroupe.android.core.model.DeviceId
import dev.usetroupe.android.core.net.ws.AuthenticatedSession
import dev.usetroupe.android.feature.hosts.ChangesRefusal
import dev.usetroupe.android.feature.hosts.ChangesRequestStatus
import dev.usetroupe.android.feature.hosts.DeviceChangesBannerUi

/** Where THIS device's request to make changes on one host stands. */
sealed interface ChangesStatus {
    /** Not a view-only Troupe Connect device, or nothing to show. */
    data object None : ChangesStatus

    /** View only with no open request: offer "Ask to make changes". */
    data object Available : ChangesStatus

    /** `devices.request_changes` is on its way. */
    data object Asking : ChangesStatus

    /** View only for now; [code] is the code the owner checks, null while it is unknown. */
    data class Requested(val code: String?) : ChangesStatus {
        override fun toString(): String = "Requested(code=${code?.let { "<set>" }})"
    }

    /** The host said no for now. */
    data class Refused(val kind: ChangesRefusalKind) : ChangesStatus

    /** The owner approved: show the one-time snackbar, then acknowledge. */
    data object Approved : ChangesStatus
}

/** What to send after a sign-in was noted. Both effects send `devices.request_changes`. */
enum class ChangesEffect {
    None,

    /** The request is open but this device holds no code for it (the status is already [ChangesStatus.Asking]). */
    FetchCode,

    /** The request is open and its code stays on screen while the host is asked again, in case it renewed it. */
    RefreshCode,
}

/**
 * THIS device's request to make changes on one host, as a value: every transition returns the
 * next one. Mirrors the PWA's `src/renderer/lib/device-changes-request.ts` and Rune's
 * `model::device_changes::ThisDeviceChanges`.
 *
 * [deviceId] is the device the status belongs to: a code is kept only for it, so a re-paired
 * device starts over. [refreshing] is true while a re-check of the shown code is in flight.
 */
data class DeviceChanges(
    val status: ChangesStatus = ChangesStatus.None,
    val hostName: String? = null,
    val deviceId: DeviceId? = null,
    val refreshing: Boolean = false,
) {
    /** "Ask to make changes" is offered: nothing open, or a refusal that may lift. */
    val canAsk: Boolean
        get() = status == ChangesStatus.Available || (status is ChangesStatus.Refused && status.kind.canAskAgain)

    /**
     * Update from a signed `authenticate` reply (`payloads.rs` `DeviceAuthenticateReply`). The
     * owner's answer arrives this way: approving or declining closes the device's sockets with
     * `1012` and the next sign-in states the new access (`src-tauri/src/web/auth/devices.rs`).
     */
    fun noteAuthenticated(session: AuthenticatedSession): Pair<DeviceChanges, ChangesEffect> {
        val sameDevice = deviceId == session.device.id
        val wasOpen = status is ChangesStatus.Requested || status == ChangesStatus.Asking
        val base = DeviceChanges(
            hostName = session.host.displayName.ifBlank { null } ?: hostName,
            deviceId = session.device.id,
        )
        val changes = session.changes
        return when (session.device.access) {
            // Only the device the request was open on was approved; a host where this device
            // already had full control is not news.
            DeviceAccess.FullControl -> {
                val approved = (sameDevice && wasOpen) || status == ChangesStatus.Approved
                (if (approved) base.copy(status = ChangesStatus.Approved) else base) to ChangesEffect.None
            }
            DeviceAccess.ViewOnly -> when {
                // Only a Troupe Connect device can ask; a paired view-only device has nothing to show.
                !changes.requested && !changes.canRequest -> base to ChangesEffect.None
                // A refusal that may lift by itself stays until this device asks again.
                !changes.requested && sameDevice && status is ChangesStatus.Refused && status.kind.canAskAgain ->
                    base.copy(status = status) to ChangesEffect.None
                !changes.requested -> base.copy(status = ChangesStatus.Available) to ChangesEffect.None
                changes.code != null -> base.copy(status = ChangesStatus.Requested(changes.code)) to ChangesEffect.None
                // A later sign-in carries no code: keep showing the one this device holds.
                sameDevice && status is ChangesStatus.Requested && status.code != null ->
                    base.copy(status = status, refreshing = true) to ChangesEffect.RefreshCode
                else -> base.copy(status = ChangesStatus.Asking) to ChangesEffect.FetchCode
            }
            else -> base to ChangesEffect.None
        }
    }

    /** "Ask to make changes": the [ChangesStatus.Asking] value, or null when this device may not ask now. */
    fun beginAsk(): DeviceChanges? = if (canAsk) copy(status = ChangesStatus.Asking, refreshing = false) else null

    /** The code `devices.request_changes` answered with. */
    fun applyCode(code: String): DeviceChanges = when {
        status == ChangesStatus.Asking || (refreshing && status is ChangesStatus.Requested) ->
            copy(status = ChangesStatus.Requested(code), refreshing = false)
        else -> copy(refreshing = false)
    }

    /** `devices.request_changes` was refused. A failed re-check keeps the code on screen. */
    fun applyRefusal(kind: ChangesRefusalKind): DeviceChanges =
        if (status == ChangesStatus.Asking) copy(status = ChangesStatus.Refused(kind), refreshing = false) else copy(refreshing = false)

    /** The approval snackbar was shown. */
    fun acknowledgeApproved(): DeviceChanges = if (status == ChangesStatus.Approved) copy(status = ChangesStatus.None) else this

    fun toUi(): DeviceChangesBannerUi = DeviceChangesBannerUi(
        status = when (status) {
            ChangesStatus.None -> ChangesRequestStatus.None
            ChangesStatus.Available -> ChangesRequestStatus.Available
            ChangesStatus.Asking -> ChangesRequestStatus.Asking
            is ChangesStatus.Requested -> ChangesRequestStatus.Requested
            is ChangesStatus.Refused -> ChangesRequestStatus.Refused
            ChangesStatus.Approved -> ChangesRequestStatus.Approved
        },
        code = (status as? ChangesStatus.Requested)?.code,
        hostName = hostName,
        refusal = (status as? ChangesStatus.Refused)?.kind?.let(::refusalUi),
        canAsk = canAsk,
    )

    private companion object {
        fun refusalUi(kind: ChangesRefusalKind): ChangesRefusal = when (kind) {
            ChangesRefusalKind.Denied -> ChangesRefusal.Denied
            ChangesRefusalKind.TooSoon -> ChangesRefusal.TooSoon
            ChangesRefusalKind.HostViewOnly -> ChangesRefusal.HostViewOnly
            ChangesRefusalKind.AdminViewOnly -> ChangesRefusal.AdminViewOnly
            ChangesRefusalKind.Busy -> ChangesRefusal.Busy
            ChangesRefusalKind.Failed -> ChangesRefusal.Failed
        }
    }
}
