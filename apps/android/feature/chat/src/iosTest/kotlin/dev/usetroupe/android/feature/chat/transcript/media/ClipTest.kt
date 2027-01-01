package dev.usetroupe.android.feature.chat.transcript.media

import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue
import okio.Buffer
import okio.FileSystem
import okio.Path.Companion.toPath
import platform.AVFoundation.*
import platform.CoreMedia.CMTimeGetSeconds
import platform.Foundation.NSDate
import platform.Foundation.NSRunLoop
import platform.Foundation.NSTemporaryDirectory
import platform.Foundation.NSURL
import platform.Foundation.NSUUID
import platform.Foundation.dateWithTimeIntervalSinceNow
import platform.Foundation.runUntilDate

/** What `AVPlayer` makes of what the app hands it. */
class ClipTest {
    private val folder = "${NSTemporaryDirectory()}clip-${NSUUID().UUIDString}".toPath().also { FileSystem.SYSTEM.createDirectories(it) }
    private val said = mutableListOf<String>()
    private val events = object : AudioEvents {
        override fun onStart(durationMs: Long?) = said.plusAssign("start $durationMs")

        override fun onPause() = said.plusAssign("pause")

        override fun onEnd() = said.plusAssign("end")

        override fun onError() = said.plusAssign("error")
    }

    @AfterTest
    fun clean() = FileSystem.SYSTEM.deleteRecursively(folder)

    /** Silence, 8,000 samples of 16 bits a second. */
    private fun wav(seconds: Double): ByteArray {
        val samples = (seconds * 8_000).toInt() * 2
        return Buffer().writeUtf8("RIFF").writeIntLe(36 + samples).writeUtf8("WAVEfmt ").writeIntLe(16)
            .writeShortLe(1).writeShortLe(1).writeIntLe(8_000).writeIntLe(16_000).writeShortLe(2).writeShortLe(16)
            .writeUtf8("data").writeIntLe(samples).write(ByteArray(samples)).readByteArray()
    }

    private fun file(name: String, bytes: ByteArray): String = (folder / name).also { FileSystem.SYSTEM.write(it) { write(bytes) } }.toString()

    private val clips = mutableListOf<Clip>()

    private fun sound(path: String, mime: String? = null): AudioPlayer = ClipAudio(Clip.of(PlayState.Ready(path, mime)).also { clips += it }, events)

    /** Null when AVFoundation can make nothing of it. */
    private fun lengthOf(asset: AVURLAsset): Double? {
        var read = false
        asset.loadValuesAsynchronouslyForKeys(listOf("duration")) { read = true }
        assertTrue(until { read })
        return if (asset.statusOfValueForKey("duration", error = null) == AVKeyValueStatusLoaded) CMTimeGetSeconds(asset.duration) else null
    }

    private fun until(seconds: Int = 20, there: () -> Boolean): Boolean {
        repeat(seconds * 20) {
            if (there()) return true
            NSRunLoop.mainRunLoop.runUntilDate(NSDate.dateWithTimeIntervalSinceNow(0.05))
        }
        return there()
    }

    /**
     * Runs [test] where `AVPlayer` plays at all. A test process without a sound device, or one the simulator gives no
     * player, says so with AVFoundation's own error on a plain file, and the walk through the app has to show it.
     */
    private fun whereSoundPlays(name: String, test: () -> Unit) {
        val plain = AVPlayer.playerWithURL(NSURL.fileURLWithPath(file("plain.wav", wav(5.0))))
        plain.play()
        val plays = until(60) { plain.currentItem?.status == AVPlayerItemStatusFailed || CMTimeGetSeconds(plain.currentTime()) > 0 } &&
            plain.currentItem?.status != AVPlayerItemStatusFailed
        val why = plain.currentItem?.error
        plain.replaceCurrentItemWithPlayerItem(null)
        if (plays) test() else println("SKIPPED $name: a plain AVPlayer does not play a plain wav file in this process, $why")
    }

    @Test
    fun aFileWhoseNameSaysNothingIsKnownByItsType() {
        val path = file("4712.audio", wav(0.5))
        assertEquals(0.5, lengthOf(assetOf(path, "audio/wav")))
        println("without its type it lasts ${lengthOf(assetOf(path))}")
    }

    @Test
    fun aSoundWhoseNameSaysNothingPlaysByItsType() = whereSoundPlays("aSoundWhoseNameSaysNothingPlaysByItsType") {
        val player = sound(file("4711.audio", wav(0.5)), "audio/wav")
        assertTrue(until { "end" in said }, "it said $said, ${clips.map { it.player.currentItem?.error }}")
        assertEquals(listOf("start 500", "end"), said)
        player.release()
    }

    @Test
    fun aSoundThatIsNoneSaysSo() {
        val player = assertNotNull(audioPlayer(PlayState.Ready(file("none.audio", ByteArray(500) { it.toByte() }), "audio/wav"), events))
        assertTrue(until { said.isNotEmpty() })
        assertEquals(listOf("error"), said)
        player.release()
    }

    @Test
    fun aSecondSoundPausesTheFirst() = whereSoundPlays("aSecondSoundPausesTheFirst") {
        val first = sound(file("a.wav", wav(30.0)))
        assertTrue(until { "start 30000" in said }, "it said $said, ${clips.map { it.player.currentItem?.error }}")
        assertNotNull(first.seek)(20_000)
        assertTrue(until { first.positionMs > 20_000 }, "it is at ${first.positionMs}")

        val second = sound(file("b.wav", wav(31.0)))
        assertTrue(until { "start 31000" in said }, "it said $said, ${clips.map { it.player.currentItem?.error }}")
        assertEquals(listOf("start 30000", "pause", "start 31000"), said)
        first.release()
        second.release()
    }

    /** With the sound in place of a video, whose bytes nobody can write by hand. */
    @Test
    fun aClipOfAComputerPlaysFromWhereItIs() {
        val bytes = wav(60.0)
        val asked = mutableListOf<Long>()
        var closed = false
        val parts = object : MediaParts {
            override val name = "a clip of 60 s.wav"
            override val size = bytes.size.toLong()

            override suspend fun read(offset: Long, most: Int): ByteArray {
                asked += offset
                return bytes.copyOfRange(offset.toInt(), minOf(bytes.size, offset.toInt() + most))
            }

            override suspend fun close() {
                closed = true
            }
        }
        val served = PartsToPlayer(parts)
        assertEquals(60.0, lengthOf(served.asset))
        whereSoundPlays("aClipOfAComputerPlaysFromWhereItIs") {
            val clip = Clip.of(PlayState.InParts(parts))
            clip.play()
            assertTrue(until { clip.positionMs > 0 }, "failed with ${clip.player.currentItem?.error} after $asked")
            assertEquals(60_000, clip.durationMs)
            clip.seek(50_000)
            assertTrue(until { clip.positionMs in 50_001..59_000 })
            assertNull(clip.failure)
            clip.release()
        }
        served.close()
        assertTrue(until { closed })
    }

    private fun served(bytes: ByteArray, called: String, type: String?): Double? {
        val player = PartsToPlayer(
            object : MediaParts {
                override val name = called
                override val size = bytes.size.toLong()
                override val mime = type

                override suspend fun read(offset: Long, most: Int) = bytes.copyOfRange(offset.toInt(), minOf(bytes.size.toLong(), offset + most).toInt())

                override suspend fun close() = Unit
            },
        )
        return lengthOf(player.asset).also { player.close() }
    }

    /** AVFoundation would fetch what it names past the app's own rules, over plain http and from the home network too. */
    @Test
    fun aListOfAddressesIsNeverPlayed() {
        assertEquals(0.5, served(wav(0.5), "sound.wav", "audio/wav"))
        for (type in listOf("audio/mpegurl", "application/vnd.apple.mpegurl", "audio/x-mpegurl")) assertNull(served(wav(0.5), "sound.m3u8", type), type)
        assertNull(served(wav(0.5), "sound.wav", "audio/mpegurl"), "the server says it is a list")

        val list = "#EXTM3U\n#EXT-X-TARGETDURATION:5\n#EXTINF:5,\nhttp://127.0.0.1/a.ts\n#EXT-X-ENDLIST\n".encodeToByteArray()
        for (type in listOf("video/mp4", "audio/mpegurl", null)) assertNull(served(list, "film.mp4", type), "$type")
        assertNull(lengthOf(assetOf(file("film.m3u8", list))))
        assertNull(lengthOf(assetOf(file("film.mp4", list), "audio/mpegurl")))
    }

    @Test
    fun aListIsKnownByItsFirstBytes() {
        assertTrue(isPlaylist("#EXTM3U\n#EXTINF:5,".encodeToByteArray()))
        assertTrue(isPlaylist("\uFEFF\r\n#EXTM3U".encodeToByteArray()))
        assertFalse(isPlaylist(wav(0.1)))
        assertFalse(isPlaylist(ByteArray(0)))
    }

    @Test
    fun aKindThePhoneHasNoReaderForIsNotCalledBroken() {
        assertEquals(MediaFailure.NoPlayer, failureOf(AVFoundationErrorDomain, AVErrorFileFormatNotRecognized))
        assertEquals(MediaFailure.Broken, failureOf(AVFoundationErrorDomain, AVErrorFailedToParse))
        assertEquals(MediaFailure.Broken, failureOf(null, null))
    }
}
