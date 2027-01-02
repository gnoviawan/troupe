package dev.usetroupe.android.core.data.identity

import android.content.Context
import dev.usetroupe.android.core.data.session.TroupeDataStores

fun InstallIdStore.Companion.create(context: Context): InstallIdStore =
    InstallIdStore(TroupeDataStores.preferences(context, TroupeDataStores.IDENTITY))
