package dev.usetroupe.android.updates

import androidx.compose.runtime.staticCompositionLocalOf
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow

/**
 * A version of this app that goes over the one that runs. [bytes] is what it costs to download, [number] what
 * people call it.
 */
data class NewVersion(val code: Long, val bytes: Long, val number: String = code.toString())

/** How it stands with the next version of this app. */
sealed interface Update {
    /** The version this is about; null when none is known that is newer. */
    val version: NewVersion? get() = null

    /** GitHub answered not long ago, and had nothing newer. */
    data object UpToDate : Update

    /** Nobody knows: GitHub was not asked lately. */
    data object NotLooked : Update

    /** The person asked whether there is a new version. */
    data object Looking : Update

    /** It is not on this phone. It comes by itself on Wi-Fi, unless it is [byHand]: then the person has to say so. */
    data class Found(override val version: NewVersion, val byHand: Boolean) : Update

    /** Android does not let this app install anything yet. */
    data class NeedsPermission(override val version: NewVersion?) : Update

    data class Downloading(override val version: NewVersion) : Update

    /** On this phone and checked. It installs by itself while nobody uses the app, unless it is [byHand]. */
    data class Ready(override val version: NewVersion, val byHand: Boolean) : Update

    data class Installing(override val version: NewVersion) : Update

    data class Failed(override val version: NewVersion?, val why: Why) : Update

    enum class Why {
        /** GitHub did not answer. */
        Unreachable,

        /** The description and the file are not of one version: one of them is still on its way to GitHub. */
        HalfPublished,

        /** This phone has no room for it. */
        Room,

        /** Not this app, not the version it was said to be, or signed by somebody else. */
        WrongFile,

        /** Android did not install it. */
        Refused,
    }
}

/** [putAway] is the version whose note on Home the person put away. */
data class UpdatesState(val automatic: Boolean, val update: Update, val putAway: Long? = null)

/**
 * This app's own updates. Only the nightly installs them (`src/selfUpdate`); a store does it for every
 * other build, and refuses one that may install apps, so those have [None] (`src/noUpdate`).
 */
interface AppUpdates {
    /** Null while it is not read yet, and for good in a build without updates of its own. */
    val state: StateFlow<UpdatesState?>

    /** The app's process started, for whatever reason. */
    fun start()

    fun setAutomatic(on: Boolean)

    /** The one thing that goes on from [state]: look, download, or install. */
    fun proceed()

    /** The note about [version] on Home has been read. */
    fun putAway(version: NewVersion)

    object None : AppUpdates {
        override val state: StateFlow<UpdatesState?> = MutableStateFlow(null)

        override fun start() = Unit

        override fun setAutomatic(on: Boolean) = Unit

        override fun proceed() = Unit

        override fun putAway(version: NewVersion) = Unit
    }
}

val LocalAppUpdates = staticCompositionLocalOf<AppUpdates> { AppUpdates.None }
