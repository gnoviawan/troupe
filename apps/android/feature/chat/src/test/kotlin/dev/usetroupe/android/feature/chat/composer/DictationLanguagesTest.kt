package dev.usetroupe.android.feature.chat.composer

import java.util.Locale
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class DictationLanguagesTest {
    @Test
    fun thePhonesFirstLanguageIsTheDefaultAndAnEnglishKeyboardDoesNotOverrideIt() {
        assertEquals("id-ID", PhoneLanguages(listOf("id-ID", "en-US"), keyboard = "en-US").default)
        assertEquals("en-GB", PhoneLanguages(listOf("en-GB"), keyboard = "en-US").default)
        assertEquals("en-US", PhoneLanguages(emptyList()).default)
    }

    @Test
    fun anIndonesianKeyboardOnAnEnglishPhoneIsTheDefault() {
        assertEquals("id-ID", PhoneLanguages(listOf("en-US"), keyboard = "id-ID").default)
        assertEquals("de-AT", PhoneLanguages(listOf("en-US", "de-AT"), keyboard = "de-DE").default)
    }

    @Test
    @Config(sdk = [34], qualifiers = "in-rID")
    fun theSystemsLanguageIsReadAsAModernTag() {
        assertEquals("id-ID", phoneLanguages(RuntimeEnvironment.getApplication()).locales.first())
    }

    @Test
    fun androidsOwnLanguagesAreOfferedWithoutItsTestOnes() {
        val offered = phoneLanguages(RuntimeEnvironment.getApplication()).offered
        assertTrue("id-ID" in offered)
        assertTrue(offered.none { it.endsWith("-XA") || it.endsWith("-XB") })
    }

    @Test
    fun aTagDropsScriptAndPreferencesAndGainsItsUsualRegion() {
        assertEquals("id-ID", speechTag(Locale.forLanguageTag("id")))
        assertEquals("en-US", speechTag(Locale.forLanguageTag("en-US-u-fw-mon-mu-celsius")))
        assertEquals("zh-TW", speechTag(Locale.forLanguageTag("zh-Hant-TW")))
        assertEquals(null, speechTag(Locale.ROOT))
    }

    @Test
    fun aTagIsMatchedToTheOneTheRecognizerLists() {
        val support = SpeechSupport(online = setOf("en-GB", "en-US", "id-ID", "cmn-Hans-CN", "cmn-Hant-TW"))
        assertEquals("id-ID", support.tagFor("id-ID"))
        assertEquals("en-US", support.tagFor("en-ID"))
        assertEquals("cmn-Hant-TW", support.tagFor("zh-TW"))
        assertEquals("jv-ID", support.tagFor("jv-ID"))
        assertEquals("en-US", null.tagFor("en-ID"))
        assertEquals("en-AU", null.tagFor("en-AU"))
    }

    @Test
    fun namesAndCodesAreTheOnesTheRowShows() {
        assertEquals("ID", languageCode("id-ID"))
        assertEquals("Indonesian", languageName("id-ID"))
        assertEquals("United States", regionName("en-US"))
    }
}
