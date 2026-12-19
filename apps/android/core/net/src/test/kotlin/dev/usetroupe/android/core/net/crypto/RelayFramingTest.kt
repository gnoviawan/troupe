package dev.usetroupe.android.core.net.crypto

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test

class RelayFramingTest {
    @Test
    fun binary_frames_use_the_bin_prefix_both_ways() {
        val bytes = byteArrayOf(0, 1, 2, -3, -2, -1)
        assertEquals("__bin__:AAEC_f7_", RelayFraming.encodeBinary(bytes))
        assertArrayEquals(bytes, (RelayFraming.decode("__bin__:AAEC_f7_") as RelayPlaintext.Binary).bytes)
        assertEquals(RelayPlaintext.Binary(ByteArray(0)), RelayFraming.decode("__bin__:"))
    }

    @Test
    fun text_frames_pass_through() {
        assertEquals(RelayPlaintext.Text("""{"type":"ping"}"""), RelayFraming.decode("""{"type":"ping"}"""))
        assertEquals(RelayPlaintext.Text("__bin_:x"), RelayFraming.decode("__bin_:x"))
    }

    @Test
    fun negative_a_binary_frame_with_bad_base64url_is_refused() {
        val error = assertThrows(E2eeException::class.java) { RelayFraming.decode("__bin__:AA==") }
        assertEquals(E2eeFailure.InvalidFrame, error.failure)
    }
}
