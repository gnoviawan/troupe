package dev.usetroupe.android.fakes

import dev.usetroupe.android.feature.chat.transcript.media.VideoInfo
import dev.usetroupe.android.session.SessionPort
import dev.usetroupe.android.ui.MediaSource
import dev.usetroupe.android.ui.ReplyMediaLoader
import dev.usetroupe.android.ui.VideoReader
import dev.usetroupe.android.ui.WebMedia
import dev.usetroupe.android.ui.replyMediaLoader
import okio.Path

/** A web that has nothing. */
object NoWeb : WebMedia {
    override suspend fun <T : Any> read(url: String, most: Long, use: suspend (MediaSource) -> T?): T? = null
}

object NoVideos : VideoReader {
    override suspend fun ofFile(path: Path): VideoInfo? = null

    override suspend fun ofBytes(bytes: ByteArray, mime: String): VideoInfo? = null

    override suspend fun ofAddress(url: String): VideoInfo? = null
}

/** The files of the computers [sessions] reaches, and nothing from the web. */
fun mediaOf(sessions: SessionPort = FakeSessions(FakeWorkspace())): ReplyMediaLoader = replyMediaLoader(sessions, NoWeb, NoVideos)
