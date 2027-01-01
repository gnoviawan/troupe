package dev.usetroupe.android.updates

import dev.usetroupe.android.core.model.TroupeJson
import java.io.File
import java.io.IOException
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.SerializationException
import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response

/** What `troupe-staging.json` says about the file beside it. The nightly job writes it (`.github/scripts/android-nightly-json.sh`). */
@Serializable
internal data class Release(val versionCode: Long, val size: Long, val sha256: String, val versionName: String = "") {
    /** The build number in the name, as About and the release page show it. The code is a thousand more. */
    val version: NewVersion
        get() = NewVersion(versionCode, size, BUILD_NUMBER.find(versionName)?.value ?: versionCode.toString())

    val makesSense: Boolean get() = versionCode in 1..Int.MAX_VALUE && size in 1..LARGEST && SHA256.matches(sha256)
}

private const val LARGEST = 300_000_000L
private val SHA256 = Regex("[0-9a-f]{64}")
private val BUILD_NUMBER = Regex("(?<=-staging\\.)[0-9]{1,9}(?=\\+)")

/** Where the newest version is. Everything can throw an [IOException], and [NotThere] when it is between two versions. */
internal interface UpdateFeed {
    suspend fun latest(): Release

    /** Writes the newest version to [to], and stops once it is larger than [atMost]. */
    suspend fun download(to: File, atMost: Long)

    /** The file is not there. While a nightly is published, the old one is gone for a moment. */
    class NotThere : IOException()
}

/**
 * The files of one GitHub release, at fixed names under [base]. It goes nowhere but there and to GitHub's own
 * file servers, whatever an answer says.
 */
internal class ReleaseFeed(base: String) : UpdateFeed {
    private val base: HttpUrl = base.toHttpUrl()
    private val http by lazy {
        OkHttpClient.Builder().followRedirects(false).connectTimeout(20, TimeUnit.SECONDS).readTimeout(30, TimeUnit.SECONDS).build()
    }

    override suspend fun latest(): Release = withContext(Dispatchers.IO) {
        open("troupe-staging.json").use { answer ->
            val words = answer.body.source().apply { request(LARGEST_JSON) }.buffer
            if (words.size > LARGEST_JSON) throw IOException("The description of the newest version is too long")
            val release = try {
                TroupeJson.decodeFromString(Release.serializer(), words.readUtf8())
            } catch (e: SerializationException) {
                throw IOException("The description of the newest version cannot be read", e)
            }
            release.takeIf { it.makesSense } ?: throw IOException("The description of the newest version makes no sense")
        }
    }

    override suspend fun download(to: File, atMost: Long) = withContext(Dispatchers.IO) {
        open("troupe-staging.apk").use { answer ->
            to.outputStream().use { out ->
                val from = answer.body.byteStream()
                val buffer = ByteArray(64 * 1024)
                var written = 0L
                while (written <= atMost) {
                    ensureActive()
                    val read = from.read(buffer)
                    if (read < 0) break
                    out.write(buffer, 0, read)
                    written += read
                }
            }
        }
    }

    private fun open(name: String): Response {
        var url = base.newBuilder().addPathSegment(name).build()
        repeat(MOST_HOPS) {
            if (!url.isOurs) throw IOException("An update does not come from ${url.host}")
            val answer = http.newCall(Request.Builder().url(url).build()).execute()
            if (answer.isSuccessful) return answer
            answer.close()
            if (answer.code == 404) throw UpdateFeed.NotThere()
            url = answer.header("Location")?.takeIf { answer.isRedirect }?.let(url::resolve) ?: throw IOException("GitHub answered ${answer.code}")
        }
        throw IOException("GitHub sent this phone around in circles")
    }

    private val HttpUrl.isOurs: Boolean
        get() = (scheme == base.scheme && host == base.host && port == base.port) || (isHttps && host.endsWith(".githubusercontent.com"))

    private companion object {
        const val LARGEST_JSON = 64L * 1024
        const val MOST_HOPS = 5
    }
}
