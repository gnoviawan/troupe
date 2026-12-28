package dev.usetroupe.android.notifications

import android.content.Context
import dev.usetroupe.android.core.data.R
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.unifiedpush.android.connector.UnifiedPush
import org.xmlpull.v1.XmlPullParser

/** What this phone keeps stays on it: a new one gets an address of its own, and no copy lies in the cloud. */
@RunWith(RobolectricTestRunner::class)
class PushTransferTest {
    private val context: Context = RuntimeEnvironment.getApplication()

    private fun leftBehind(section: String, domain: String, rules: Int = R.xml.data_extraction_rules): Set<String> = buildSet {
        val xml = context.resources.getXml(rules)
        var inside = false
        while (xml.next() != XmlPullParser.END_DOCUMENT) {
            if (xml.name == section) inside = xml.eventType == XmlPullParser.START_TAG
            if (inside && xml.eventType == XmlPullParser.START_TAG && xml.name == "exclude" && xml.getAttributeValue(null, "domain") == domain) {
                add(xml.getAttributeValue(null, "path"))
            }
        }
    }

    private fun nothingOfThisPhoneIn(section: String, rules: Int = R.xml.data_extraction_rules) {
        // Opens the library's own database.
        UnifiedPush.getSavedDistributor(context)
        val databases = context.databaseList().toSet()
        assertTrue(databases.isNotEmpty())
        assertEquals(emptySet<String>(), databases + "troupe.db" - leftBehind(section, "database", rules))
        assertTrue("push.preferences_pb is in it", "datastore" in leftBehind(section, "file", rules))
        assertEquals(setOf("."), leftBehind(section, "sharedpref", rules))
    }

    @Test
    fun thePushLibrarysAddressesStayOnTheOldPhone() = nothingOfThisPhoneIn("device-transfer")

    @Test
    fun aBackupInTheCloudHasNothingOfThisPhone() = nothingOfThisPhoneIn("cloud-backup")

    @Test
    fun aBackupOfAndroid11HasNothingOfThisPhone() = nothingOfThisPhoneIn("full-backup-content", R.xml.backup_rules)
}
