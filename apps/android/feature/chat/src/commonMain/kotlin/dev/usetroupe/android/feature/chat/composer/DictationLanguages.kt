package dev.usetroupe.android.feature.chat.composer

import androidx.compose.runtime.Immutable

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

/** `ID`, `EN`: the language chip. */
internal fun languageCode(tag: String): String = languageOf(tag).uppercase()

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

/** `ID` for `id-ID`, empty for a tag with no region. */
internal expect fun regionOf(tag: String): String

/** `Indonesian`. */
internal expect fun languageName(tag: String): String

/** `Indonesia`, or null for a tag with no region. */
internal expect fun regionName(tag: String): String?
