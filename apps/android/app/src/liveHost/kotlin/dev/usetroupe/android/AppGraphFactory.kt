package dev.usetroupe.android

import android.app.Application

/** Every shipped build type: the real host connections. */
internal fun createAppGraph(app: Application): AppGraph = AppContainer(app)
