package dev.usetroupe.android.feature.chat.composer

import platform.Foundation.NSLocale
import platform.Foundation.countryCode
import platform.Foundation.languageCode
import platform.Foundation.localizedStringForCountryCode
import platform.Foundation.localizedStringForLanguageCode
import platform.Foundation.preferredLanguages
import platform.UIKit.UITextInputMode

private val English = NSLocale("en")

internal actual fun regionOf(tag: String): String = NSLocale(tag).countryCode.orEmpty()

internal actual fun languageName(tag: String): String = English.localizedStringForLanguageCode(tag.substringBefore('-')) ?: tag

internal actual fun regionName(tag: String): String? = regionOf(tag).ifEmpty { null }?.let(English::localizedStringForCountryCode)

/** The phone's languages and those of its keyboards. iOS does not say which keyboard is up. */
internal fun phoneLanguages(): PhoneLanguages = PhoneLanguages(
    locales = NSLocale.preferredLanguages.mapNotNull { speechTag(it as? String) },
    keyboards = UITextInputMode.activeInputModes.mapNotNull { speechTag((it as? UITextInputMode)?.primaryLanguage) },
)

/** Language and region only, as recognizers name them: `zh-CN` for the `zh-Hans-CN` of a phone. The emoji keyboard speaks none. */
internal fun speechTag(tag: String?): String? {
    if (tag == null || tag == "emoji" || tag == "dictation") return null
    val language = NSLocale(tag).languageCode.ifEmpty { return null }
    return listOf(language, regionOf(tag)).filter { it.isNotEmpty() }.joinToString("-")
}

/** The Settings row's value: [picked] or the phone's language by name. */
fun dictationLanguageName(picked: String?): String? = languageName(picked ?: phoneLanguages().default)
