package dev.usetroupe.android

import android.app.Application
import dev.usetroupe.android.updates.AppUpdates

/** Every build type but staging: a store or a developer updates these. */
@Suppress("UNUSED_PARAMETER")
internal fun createAppUpdates(app: Application, unfinished: () -> Boolean): AppUpdates = AppUpdates.None
