package dev.usetroupe.android.nav

import android.content.ClipDescription
import android.content.ClipboardManager
import dev.usetroupe.android.platform.copyText
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment

@RunWith(RobolectricTestRunner::class)
class CopyTextTest {
    private val context = RuntimeEnvironment.getApplication()

    private fun copied(secret: Boolean): Pair<String, Boolean> {
        context.copyText("https://studio.example/#pair=one", secret)
        val clip = context.getSystemService(ClipboardManager::class.java).primaryClip!!
        return clip.getItemAt(0).text.toString() to (clip.description.extras?.getBoolean(ClipDescription.EXTRA_IS_SENSITIVE) == true)
    }

    @Test
    fun aSecretIsHiddenInThePreviewAndOtherTextIsNot() {
        assertEquals("https://studio.example/#pair=one" to true, copied(secret = true))
        assertEquals("https://studio.example/#pair=one" to false, copied(secret = false))
    }
}
