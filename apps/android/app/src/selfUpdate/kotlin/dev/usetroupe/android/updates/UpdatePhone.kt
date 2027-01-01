package dev.usetroupe.android.updates

import dev.usetroupe.android.updates.Update.Why
import java.io.File
import kotlinx.coroutines.flow.Flow

/** What the updater asks of the phone it runs on. */
internal interface UpdatePhone {
    /** The version that runs. */
    val installed: Long

    /** Android 11 and older ask the person about every update. */
    val asksEachTime: Boolean

    /** Whether the app is on the screen. */
    val inFront: Flow<Boolean>

    fun now(): Moment

    /** Whether [apk] is this app in the version of [release], newer than the one that runs and signed like it. */
    suspend fun accepts(apk: File, release: Release): Boolean

    /** Gives [apk] to Android. Null when Android has it: what came of it goes to [Updater.ended], unless this app is replaced first. */
    suspend fun install(apk: File, release: Release): Why?

    /** Looks for a new version every few hours on Wi-Fi, or not any more. */
    fun plan(on: Boolean)

    /** Once more, a few minutes after the person has left the app. */
    fun comeBack()
}

internal data class Moment(
    val unmetered: Boolean,
    /** The person let this app install apps. */
    val mayInstall: Boolean,
    /** How long the app has not been on the screen; null while it is. */
    val awayMs: Long?,
    /** Something the person typed is still on its way. */
    val unfinished: Boolean,
    /** Notifications of this app are up. Android takes them away with an update. */
    val noticesUp: Boolean,
    /** How long the version that runs has been here. */
    val installedForMs: Long,
)
