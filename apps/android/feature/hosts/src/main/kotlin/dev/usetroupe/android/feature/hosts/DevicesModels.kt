package dev.usetroupe.android.feature.hosts

import androidx.compose.runtime.Immutable

/** What a device may do on a computer. */
enum class DeviceMay(val word: String) {
    ViewOnly(DevicesCopy.VIEW_ONLY),
    MakeChanges(DevicesCopy.MAKE_CHANGES),
}

enum class DeviceKind { Phone, Computer, Browser }

/**
 * A device that waits for an answer.
 *
 * @param wantsChanges it can already look and asks to make changes
 * @param code the six digits it shows, or null when the user has to type them from it ([typed])
 */
@Immutable
data class DeviceAskUi(
    val id: String,
    val name: String,
    val askedLabel: String,
    val wantsChanges: Boolean = false,
    val code: String? = null,
    val typed: String = "",
    /** The last code did not match what the device shows. */
    val wrongCode: Boolean = false,
    val may: DeviceMay = DeviceMay.ViewOnly,
    val busy: Boolean = false,
) {
    /** What an approval sends: six digits, or null while they are not complete. */
    val answerCode: String? get() = code ?: typed.takeIf { it.length == CODE_LENGTH }

    override fun toString(): String = "DeviceAskUi(id=$id, wantsChanges=$wantsChanges, may=$may, busy=$busy)"

    companion object {
        const val CODE_LENGTH = 6
    }
}

@Immutable
data class DeviceRowUi(
    val id: String,
    val name: String,
    val kind: DeviceKind,
    val may: DeviceMay,
    val seenLabel: String,
    val thisPhone: Boolean = false,
    /** An old access link: it can only be removed. */
    val oldLink: Boolean = false,
)

/** What waits for a second yes. Each one holds what it was asked about, so a new list cannot change it. */
sealed interface DeviceConfirm {
    data class LetIn(val ask: DeviceAskUi, val code: String) : DeviceConfirm {
        override fun toString(): String = "LetIn(ask=$ask)"
    }

    /** Another device gets to make changes. */
    data class Raise(val device: DeviceRowUi) : DeviceConfirm

    /** This phone gives up making changes. */
    data class LowerThisPhone(val device: DeviceRowUi) : DeviceConfirm

    data class Remove(val device: DeviceRowUi) : DeviceConfirm
}

sealed interface DevicesBody {
    data object Loading : DevicesBody

    /** Why there is no list: this phone may only look, an older Troupe, no connection. */
    data class Note(val text: String) : DevicesBody

    data class Ready(val asks: List<DeviceAskUi>, val devices: List<DeviceRowUi>) : DevicesBody
}

@Immutable
data class DevicesUiState(
    val computer: String = "",
    val connected: Boolean = true,
    val body: DevicesBody = DevicesBody.Loading,
    /** False when the computer lets every device only look. */
    val changesAllowed: Boolean = true,
    /** Why this computer takes no change of what a device may do from here: its Troupe is older. */
    val accessLocked: String? = null,
    /** The device whose sheet is open. */
    val opened: DeviceRowUi? = null,
    val confirm: DeviceConfirm? = null,
    /** A change is on its way to the computer. */
    val busy: Boolean = false,
    /** What went wrong with the last change. */
    val error: String? = null,
    /** Who just came in over a link made on this phone. */
    val cameIn: String? = null,
)

sealed interface DevicesEvent {
    data object Back : DevicesEvent
    data object Add : DevicesEvent
    data class PickMay(val id: String, val may: DeviceMay) : DevicesEvent
    data class TypeCode(val id: String, val code: String) : DevicesEvent
    /** Asks for the second yes; it approves nothing by itself. */
    data class Approve(val id: String) : DevicesEvent
    data class Reject(val id: String) : DevicesEvent
    data class Open(val id: String) : DevicesEvent
    data object CloseDevice : DevicesEvent
    data class SetMay(val may: DeviceMay) : DevicesEvent
    data object Remove : DevicesEvent
    data object Confirm : DevicesEvent
    data object DismissConfirm : DevicesEvent
}

/** The link that lets one new device connect. */
sealed interface AddDeviceStage {
    data object Making : AddDeviceStage

    data class Ready(val url: String, val secondsLeft: Int) : AddDeviceStage {
        override fun toString(): String = "Ready(url=<redacted>, secondsLeft=$secondsLeft)"
    }

    data object Expired : AddDeviceStage

    data class Failed(val message: String, val canRetry: Boolean = true) : AddDeviceStage
}

@Immutable
data class AddDeviceUiState(val computer: String = "", val connected: Boolean = true, val stage: AddDeviceStage = AddDeviceStage.Making)

sealed interface AddDeviceEvent {
    data object Back : AddDeviceEvent
    data object NewCode : AddDeviceEvent
    data object Copy : AddDeviceEvent
    data object Share : AddDeviceEvent
}

object DevicesCopy {
    const val TITLE = "Devices"
    const val ADD = "Add a device"
    const val LEAD = "Who can open this computer."
    const val VIEW_ONLY = "View only"
    const val MAKE_CHANGES = "Make changes"
    const val THIS_PHONE = "This phone"
    const val UNNAMED = "A device without a name"

    fun waiting(count: Int): String = "$count waiting"

    const val WANTS_IN = "Wants to connect. Check that it shows this code."
    const val WANTS_IN_TYPE = "Wants to connect. Type the code it shows."
    const val WANTS_CHANGES = "Wants to make changes. Check that it shows this code."
    const val WANTS_CHANGES_TYPE = "Wants to make changes. Type the code it shows."
    const val CODE_FIELD = "Six-digit code"
    const val WRONG_CODE = "That code does not match. Type the code it shows now."
    const val WHAT_IT_MAY_DO = "What it may do"
    const val APPROVE = "Approve"
    const val REJECT = "Reject"
    const val KEEP_VIEW_ONLY = "Keep view only"
    const val NEEDS_ANSWER = "Needs your answer"

    const val VIEW_ONLY_DETAIL = "It can read chats and files, and change nothing."
    const val MAKE_CHANGES_DETAIL = "It can prompt agents, run commands, edit files and manage these devices."
    const val COMPUTER_VIEW_ONLY = "This computer lets every device only look."
    const val LAST_SEEN = "Last seen"
    const val OLD_LINK = "Old access link"
    const val OLD_LINK_DETAIL = "It came in through an old link. To change what it may do, remove it and add it again."
    const val REMOVE = "Remove this device"
    const val REMOVE_SHORT = "Remove"
    const val CANCEL = "Cancel"

    const val NOT_ALLOWED = "This phone can only look, so it cannot see or change who else can open this computer."
    const val UNSUPPORTED = "Update Troupe on this computer to manage its devices from here."
    const val OFFLINE = "Not connected. The devices show when this computer is back."

    const val GONE = "This device was already answered or removed somewhere else."
    const val NOT_ANSWERED = "The computer did not answer. Check the list before you try again."
    fun updateToChange(computer: String): String = "Update Troupe on ${computer.ifEmpty { "this computer" }} to change this from here."
    fun updateToAdd(computer: String): String = "Update Troupe on ${computer.ifEmpty { "this computer" }} to add a device from here."
    fun cameIn(name: String): String = "$name can now open this computer. It can only look."
    const val LOST_ACCESS = "This phone may no longer manage devices."

    fun letInTitle(name: String): String = "Approve $name?"
    fun letInBody(computer: String): String = "Only if the device you mean shows this code. It can then open $computer."
    fun raiseTitle(name: String): String = "Let $name make changes?"
    fun raiseBody(computer: String): String = "It can then prompt agents, run commands and edit files on $computer, and approve or remove devices, this phone too."
    const val LOWER_TITLE = "Change this phone to View only?"
    fun lowerBody(computer: String): String =
        "This phone can then only look at $computer, and no longer manage devices. Only another device that can make changes, or $computer itself, can undo this."
    fun removeTitle(name: String): String = "Remove $name?"
    fun removeBody(computer: String): String = "It loses $computer at once and has to connect again to come back."
    const val REMOVE_SELF_TITLE = "Remove this phone?"
    fun removeSelfBody(computer: String): String =
        "This phone loses $computer at once. To come back it has to connect again, and another device or $computer itself has to approve it."

    fun answerFor(name: String): String = "Code of $name"

    // Add a device
    const val ADD_LEAD = "Lets one new device connect."
    const val ADD_STEP_SCAN = "Scan this with the other phone, or open the link on the other device."
    const val ADD_STEP_APPROVE = "If it shows a code, compare and approve it here. If it shows none, it is already in, and can only look."
    const val ADD_OFFLINE = "Not connected. A new device can connect when this computer is back."
    const val QR_LABEL = "QR code for the other device"
    const val COPY_LINK = "Copy link"
    const val SHARE_LINK = "Share link"
    const val LINK_SECRET = "Send the link only to yourself. Whoever opens it first may get in."
    const val NEW_CODE = "New code"
    const val EXPIRED = "This code has expired."
    const val TRY_AGAIN = "Try again"
    const val NO_ROUTE = "Nothing outside this computer can reach it. Turn on Remote access in Troupe on the computer first."
    const val TOO_MANY = "Too many devices are waiting. Answer or reject one first."
    const val LINK_FAILED = "The computer did not make a code."

    fun timeLeft(seconds: Int): String = "Works once, for ${seconds / 60}:${(seconds % 60).toString().padStart(2, '0')} more"
}
