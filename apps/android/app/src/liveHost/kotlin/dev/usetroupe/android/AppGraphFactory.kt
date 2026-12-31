package dev.usetroupe.android

import dev.usetroupe.android.platform.PhoneServices

/** Every shipped build type: the real host connections. */
internal fun createAppGraph(phone: PhoneServices): AppGraph = AppContainer(phone)
