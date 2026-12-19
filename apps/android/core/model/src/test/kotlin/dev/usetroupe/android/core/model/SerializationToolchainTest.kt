package dev.usetroupe.android.core.model

import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Test

/**
 * Proves the module's serialization compiler plugin and JUnit wiring. The type is local to
 * this test on purpose: protocol types arrive with the model unit, sourced from
 * crates/troupe-protocol.
 */
class SerializationToolchainTest {
    @Serializable
    private data class Sample(val id: String, val count: Int = 0)

    @Test
    fun roundTripsThroughJson() {
        val json = Json { ignoreUnknownKeys = true }
        val decoded = json.decodeFromString(Sample.serializer(), """{"id":"a","count":2,"extra":true}""")
        assertEquals(Sample(id = "a", count = 2), decoded)
        assertEquals("""{"id":"a"}""", json.encodeToString(Sample.serializer(), Sample(id = "a")))
    }
}
