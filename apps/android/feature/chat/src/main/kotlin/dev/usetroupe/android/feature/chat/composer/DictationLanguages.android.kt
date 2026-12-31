package dev.usetroupe.android.feature.chat.composer

import android.content.Context
import android.content.res.Resources
import android.icu.util.ULocale
import android.speech.SpeechRecognizer
import android.view.inputmethod.InputMethodManager
import android.view.inputmethod.InputMethodSubtype
import java.util.Locale

/** `ID` for `id-ID`, empty for a tag with no region. */
internal fun regionOf(tag: String): String = Locale.forLanguageTag(tag).country

/** `Indonesian`. */
internal fun languageName(tag: String): String = Locale.forLanguageTag(tag).getDisplayLanguage(Locale.ENGLISH)

/** `Indonesia`, or null for a tag with no region. */
internal fun regionName(tag: String): String? = Locale.forLanguageTag(tag).getDisplayCountry(Locale.ENGLISH).ifEmpty { null }

/** Android's test languages, accented English and mirrored Arabic. */
private val PseudoRegions = setOf("XA", "XB")

/**
 * The phone's languages and the keyboard's. The app's own locale list is no use here: Android moves
 * the language the app is translated to (English) to the front of it, so this reads the system's.
 */
internal fun phoneLanguages(context: Context): PhoneLanguages {
    val locales = Resources.getSystem().configuration.locales
    val keyboard = context.getSystemService(InputMethodManager::class.java)
    return PhoneLanguages(
        locales = (0 until locales.size()).mapNotNull { speechTag(locales[it]) },
        keyboard = keyboard?.currentInputMethodSubtype?.speechTag(),
        keyboards = keyboard?.getEnabledInputMethodSubtypeList(null, true).orEmpty().mapNotNull { it.speechTag() },
        offered = Resources.getSystem().assets.locales.map(Locale::forLanguageTag)
            .filter { it.country !in PseudoRegions }
            .mapNotNull { speechTag(it) }
            .distinct(),
    )
}

private fun InputMethodSubtype.speechTag(): String? {
    @Suppress("DEPRECATION") // Keyboards that predate languageTag only set the locale.
    val tag = languageTag.ifEmpty { locale.replace('_', '-') }
    return if (mode == "keyboard") speechTag(Locale.forLanguageTag(tag)) else null
}

/** Language and region only: no script and no `-u-` regional preferences. A missing region is the language's usual one. */
internal fun speechTag(locale: Locale): String? {
    if (locale.language.isEmpty()) return null
    val region = locale.country.ifEmpty { ULocale.addLikelySubtags(ULocale.forLocale(locale)).country }
    return Locale.Builder().setLanguage(locale.language).setRegion(region).build().toLanguageTag()
}

/** The Settings row's value: [picked] or the phone's language by name; null when the phone has no recognizer. */
fun dictationLanguageName(context: Context, picked: String?): String? =
    if (SpeechRecognizer.isRecognitionAvailable(context)) languageName(picked ?: phoneLanguages(context).default) else null
