package dev.usetroupe.android.core.net

import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull

actual fun parseWebUrl(url: String): WebUrl? = url.toHttpUrlOrNull()?.let(::OkHttpWebUrl)

private class OkHttpWebUrl(private val url: HttpUrl) : WebUrl {
    override val isHttps: Boolean get() = url.isHttps

    override val host: String get() = url.host

    override val hasCredentials: Boolean get() = url.username.isNotEmpty() || url.password.isNotEmpty()

    override fun withPath(segments: List<String>, query: List<Pair<String, String>>): WebUrl {
        val builder = url.newBuilder().encodedPath("/").query(null).fragment(null)
        for (segment in segments) builder.addPathSegment(segment)
        for ((name, value) in query) builder.addQueryParameter(name, value)
        return OkHttpWebUrl(builder.build())
    }

    override fun toString(): String = url.toString()
}
