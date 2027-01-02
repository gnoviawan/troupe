package dev.usetroupe.android.feature.chat.composer

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Color
import android.net.Uri
import android.util.Base64
import dev.usetroupe.android.core.data.composer.PendingAttachment
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * A picked image becomes an attachment through [AttachmentReader.read], the one read path the
 * photo picker, the camera and the file picker share. The decoder is the real one (native
 * graphics), so a JPEG or PNG the phone can open must attach.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34])
class AttachmentReaderTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val resolver = RuntimeEnvironment.getApplication().contentResolver

    private fun fixture(name: String): Uri {
        val file = File(folder.root, name)
        javaClass.getResourceAsStream("/attach/$name")!!.use { input -> file.outputStream().use { out -> input.copyTo(out) } }
        return Uri.fromFile(file)
    }

    private fun attached(event: AssistEvent): PendingAttachment.Image {
        assertTrue("expected an attachment, got $event", event is AssistEvent.Attach)
        val attachment = (event as AssistEvent.Attach).attachment
        assertTrue("expected an image, got $attachment", attachment is PendingAttachment.Image)
        return attachment as PendingAttachment.Image
    }

    private fun decodedSize(image: PendingAttachment.Image): Pair<Int, Int> {
        val bytes = Base64.decode(image.data, Base64.NO_WRAP)
        val bitmap = BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
        return bitmap.width to bitmap.height
    }

    @Test
    fun `a JPEG from the photo picker attaches`() {
        val image = attached(AttachmentReader.read(resolver, fixture("photo.jpg"), fallbackName = "photo.jpg"))
        assertEquals("photo.jpg", image.name)
        assertEquals("image/jpeg", image.mimeType)
        assertEquals(320 to 240, decodedSize(image))
    }

    @Test
    fun `a PNG from the file picker attaches`() {
        val image = attached(AttachmentReader.read(resolver, fixture("screenshot.png"), fallbackName = "screenshot.png"))
        assertEquals(64 to 48, decodedSize(image))
    }

    @Test
    fun `a camera photo over the edge cap attaches scaled down`() {
        val file = File(folder.root, "camera.jpg")
        val bitmap = Bitmap.createBitmap(3000, 2000, Bitmap.Config.ARGB_8888).apply { eraseColor(Color.rgb(40, 90, 160)) }
        file.outputStream().use { bitmap.compress(Bitmap.CompressFormat.JPEG, 90, it) }
        val image = attached(AttachmentReader.read(resolver, Uri.fromFile(file), fallbackName = "photo.jpg"))
        assertEquals("image/jpeg", image.mimeType)
        assertEquals(AttachmentReader.MAX_EDGE_PX to 1365, decodedSize(image))
    }

    @Test
    fun `a file that is not an image is still refused as unreadable`() {
        val file = File(folder.root, "broken.jpg").apply { writeText("not a jpeg") }
        assertEquals(AssistEvent.Refused("broken.jpg could not be read."), AttachmentReader.read(resolver, Uri.fromFile(file), fallbackName = "broken.jpg"))
    }
}
