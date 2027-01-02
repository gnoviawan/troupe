package dev.usetroupe.android.core.cards.lang

import java.text.Normalizer

internal actual fun decomposed(text: String): String = Normalizer.normalize(text, Normalizer.Form.NFD)
