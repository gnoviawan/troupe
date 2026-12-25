package dev.usetroupe.android.feature.chat.composer

import android.content.Context
import android.content.res.Resources
import android.icu.util.ULocale
import android.speech.SpeechRecognizer
import android.view.inputmethod.InputMethodManager
import android.view.inputmethod.InputMethodSubtype
import androidx.compose.runtime.Immutable
import java.util.Locale

/** The languages the phone says its user speaks, as BCP 47 tags with a region (`id-ID`). */
internal data class PhoneLanguages(
    /** The phone's language list, first choice first. */
    val locales: List<String>,
    /** The keyboard's language right now. */
    val keyboard: String? = null,
    /** Every language turned on in the keyboard. */
    val keyboards: List<String> = emptyList(),
    /** Every language Android itself comes in. */
    val offered: List<String> = emptyList(),
) {
    /**
     * What to listen for until the user picks: the phone's first language, unless the keyboard is
     * on another one. An English keyboard is what most phones ship with and says nothing; any other
     * was added by the user, and names what they write in even on an English phone.
     */
    val default: String
        get() {
            val typed = keyboard?.takeIf { languageOf(it) != "en" }
            return typed?.let { tag -> locales.firstOrNull { languageOf(it) == languageOf(tag) } ?: tag }
                ?: locales.firstOrNull()
                ?: "en-US"
        }

    /** One tag per language, the phone's own first. */
    val spoken: List<String>
        get() = (locales + listOfNotNull(keyboard) + keyboards).distinctBy(::languageOf)
}

/** What the recognizer reports it can do, as the tags it uses. */
internal data class SpeechSupport(
    /** Ready on this phone, with or without a network. */
    val installed: Set<String> = emptySet(),
    /** Recognized over the network. */
    val online: Set<String> = emptySet(),
    /** Recognized on this phone after a download. */
    val downloadable: Set<String> = emptySet(),
) {
    val all: Set<String> get() = installed + online + downloadable
}

/** The languages the dictation row and its sheet show. */
@Immutable
data class VoiceLanguages(
    val current: String = "en-US",
    /** The user's own languages, [current] among them. */
    val spoken: List<String> = listOf(current),
    /** The rest the recognizer reports, or all of Android's when it reports nothing. */
    val others: List<String> = emptyList(),
    /** Of [spoken], those with an offline pack this phone does not have yet. */
    val downloadable: List<String> = emptyList(),
    /** Recognized together with [current] in one sentence. */
    val mixed: List<String> = emptyList(),
    val download: LanguageDownload? = null,
)

@Immutable
data class LanguageDownload(val language: String, val state: DownloadState)

@Immutable
sealed interface DownloadState {
    data class Running(val percent: Int) : DownloadState

    /** The recognizer took the request and reports nothing more, not even a failure. */
    data object Scheduled : DownloadState

    data object Done : DownloadState

    data object Failed : DownloadState
}

/** The language of a tag: `id` for `id-ID`. Recognizers say `cmn` for the Chinese the phone calls `zh`. */
internal fun languageOf(tag: String): String = when (val language = tag.substringBefore('-').lowercase()) {
    "cmn" -> "zh"
    else -> language
}

private fun regionOf(tag: String): String = Locale.forLanguageTag(tag).country

/** `ID`, `EN`: the language chip. */
internal fun languageCode(tag: String): String = languageOf(tag).uppercase()

/** `Indonesian`. */
internal fun languageName(tag: String): String = Locale.forLanguageTag(tag).getDisplayLanguage(Locale.ENGLISH)

/** `Indonesia`, or null for a tag with no region. */
internal fun regionName(tag: String): String? = Locale.forLanguageTag(tag).getDisplayCountry(Locale.ENGLISH).ifEmpty { null }

/** English as recognizers list it. `en-ID`, the tag of an English phone in Indonesia, is not here. */
private val EnglishRegions = setOf("US", "GB", "AU", "CA", "GH", "HK", "IE", "IN", "KE", "NG", "NZ", "PH", "PK", "SG", "TZ", "ZA")

/**
 * The tag this recognizer knows [tag] by: the same region, then US English, then any region of the
 * language. A language it does not list is sent as it is, so the recognizer itself refuses it.
 */
internal fun SpeechSupport?.tagFor(tag: String): String {
    val same = this?.all?.filter { languageOf(it) == languageOf(tag) }.orEmpty()
    return when {
        tag in same -> tag
        same.isNotEmpty() -> same.firstOrNull { regionOf(it) == regionOf(tag) } ?: same.firstOrNull { it == "en-US" } ?: same.first()
        languageOf(tag) == "en" && regionOf(tag) !in EnglishRegions -> "en-US"
        else -> tag
    }
}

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
