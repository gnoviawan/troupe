package dev.usetroupe.android.feature.chat.composer

import platform.Foundation.NSLocale
import platform.Foundation.countryCode
import platform.Foundation.languageCode
import platform.Foundation.localizedStringForCountryCode
import platform.Foundation.localizedStringForLanguageCode
import platform.Foundation.preferredLanguages

private val English = NSLocale("en")

internal actual fun regionOf(tag: String): String = NSLocale(tag).countryCode.orEmpty()

internal actual fun languageName(tag: String): String = English.localizedStringForLanguageCode(tag.substringBefore('-')) ?: tag

internal actual fun regionName(tag: String): String? = regionOf(tag).ifEmpty { null }?.let(English::localizedStringForCountryCode)

/** The phone's own list. Which keyboards it has is left out: Apple wants that to stay on the phone, and a language picked here can go to its recognizer. */
internal fun phoneLanguages() = PhoneLanguages(NSLocale.preferredLanguages.mapNotNull { speechTag(it as? String) })

/** Language and region only, as recognizers name them: `zh-CN` for the `zh-Hans-CN` of a phone. */
internal fun speechTag(tag: String?): String? {
    val language = NSLocale(tag ?: return null).languageCode.ifEmpty { return null }
    return listOf(language, regionOf(tag)).filter { it.isNotEmpty() }.joinToString("-")
}

/** The Settings row's value: [picked] or the phone's language by name. */
fun dictationLanguageName(picked: String?): String? = languageName(picked ?: phoneLanguages().default)
