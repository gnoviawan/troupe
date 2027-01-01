package dev.usetroupe.android.feature.chat.composer

import dev.usetroupe.android.core.data.composer.PendingAttachment
import kotlin.io.encoding.Base64
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertContentEquals
import kotlin.test.assertEquals
import kotlin.test.assertIs
import kotlin.test.assertNotNull
import okio.FileSystem
import okio.Path.Companion.toPath
import org.jetbrains.skia.Bitmap
import org.jetbrains.skia.EncodedImageFormat
import org.jetbrains.skia.Image
import platform.Foundation.NSTemporaryDirectory
import platform.Foundation.NSURL
import platform.Foundation.NSUUID

/** What a person picks, from the file to the attachment. */
class PickedUrlTest {
    private val folder = "${NSTemporaryDirectory()}picked-${NSUUID().UUIDString}".toPath().also { FileSystem.SYSTEM.createDirectories(it) }

    @AfterTest
    fun clean() = FileSystem.SYSTEM.deleteRecursively(folder)

    /** Without iOS's coordinator of files, with which this process, which is no app, reads nothing. The walk picks with it. */
    private fun read(name: String, bytes: ByteArray): AssistEvent {
        FileSystem.SYSTEM.write(folder / name) { write(bytes) }
        return AttachmentReader.read { PickedUrl(NSURL.fileURLWithPath((folder / name).toString()), fetch = { url, use -> use(url) }) }
    }

    private fun picture(width: Int, height: Int, format: EncodedImageFormat): ByteArray {
        val bitmap = Bitmap().apply {
            allocN32Pixels(width, height)
            erase(0xFFFF6600.toInt())
        }
        return assertNotNull(Image.makeFromBitmap(bitmap).encodeToData(format)).bytes
    }

    private fun image(event: AssistEvent) = assertIs<PendingAttachment.Image>(assertIs<AssistEvent.Attach>(event).attachment)

    private fun text(event: AssistEvent) = assertIs<PendingAttachment.TextFile>(assertIs<AssistEvent.Attach>(event).attachment)

    @Test
    fun aSmallPictureGoesAsItIs() {
        val png = picture(64, 48, EncodedImageFormat.PNG)
        val sent = image(read("screenshot.png", png))
        assertEquals("screenshot.png" to "image/png", sent.name to sent.mimeType)
        assertContentEquals(png, Base64.decode(sent.data))
    }

    @Test
    fun aLargePictureGoesSmallerAsAJpeg() {
        val sent = image(read("camera.png", picture(3000, 2000, EncodedImageFormat.PNG)))
        assertEquals("camera.jpg" to "image/jpeg", sent.name to sent.mimeType)
        val shown = Image.makeFromEncoded(Base64.decode(sent.data))
        assertEquals(2048 to 1365, shown.width to shown.height)
    }

    @Test
    fun aPictureIsKnownByItsBytesAndNotByItsName() {
        val jpeg = picture(64, 48, EncodedImageFormat.JPEG)
        assertEquals("image/jpeg", image(read("IMG_0001", jpeg)).mimeType)
        assertEquals("image/jpeg", image(read("saved.png", jpeg)).mimeType)
    }

    @Test
    fun aTextFileGoesAsItsWords() {
        assertEquals("# Notes", text(read("notes.md", "# Notes".encodeToByteArray())).text)
        // To iOS these are a video and nothing it knows.
        assertEquals("text/typescript", text(read("clients.ts", "export {}".encodeToByteArray())).mimeType)
        assertEquals("text/plain", text(read("Dockerfile", "FROM scratch".encodeToByteArray())).mimeType)
    }

    @Test
    fun theRestIsRefusedInTheWordsOfAndroid() {
        assertEquals(AssistEvent.Refused("film.mp4 can't be attached. Pick a photo or a text file."), read("film.mp4", ByteArray(9)))
        assertEquals(AssistEvent.Refused("log.txt is over 512 KB. Attach a smaller text file."), read("log.txt", ByteArray(512 * 1024 + 1)))
        assertEquals(AssistEvent.Refused("broken.jpg could not be read."), read("broken.jpg", "not a jpeg".encodeToByteArray()))
        val gone = PickedUrl(NSURL.fileURLWithPath((folder / "gone.txt").toString()))
        assertEquals(AssistEvent.Refused("gone.txt could not be read."), AttachmentReader.read { gone })
    }
}
