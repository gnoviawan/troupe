package dev.usetroupe.android.feature.chat.composer

import platform.Foundation.NSLocale
import platform.Foundation.countryCode
import platform.Foundation.localizedStringForCountryCode
import platform.Foundation.localizedStringForLanguageCode

private val English = NSLocale("en")

internal actual fun regionOf(tag: String): String = NSLocale(tag).countryCode.orEmpty()

internal actual fun languageName(tag: String): String = English.localizedStringForLanguageCode(tag.substringBefore('-')) ?: tag

internal actual fun regionName(tag: String): String? = regionOf(tag).ifEmpty { null }?.let(English::localizedStringForCountryCode)
