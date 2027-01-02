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

    private fun leftBehind(section: String, domain: String, rules: Int): Set<String> = buildSet {
        val xml = context.resources.getXml(rules)
        var inside = false
        while (xml.next() != XmlPullParser.END_DOCUMENT) {
            if (xml.name == section) inside = xml.eventType == XmlPullParser.START_TAG
            if (inside && xml.eventType == XmlPullParser.START_TAG && xml.name == "exclude" && xml.getAttributeValue(null, "domain") == domain) {
                add(xml.getAttributeValue(null, "path"))
            }
        }
    }

    /** One test for all three, because the library opens its database once in a process. No other test may open it. */
    @Test
    fun aTransferAndABackupHaveNothingOfThisPhone() {
        UnifiedPush.getSavedDistributor(context)
        val databases = context.databaseList().toSet()
        assertTrue("the push library opened its database in another test", databases.isNotEmpty())
        val sections = mapOf(
            "device-transfer" to R.xml.data_extraction_rules,
            "cloud-backup" to R.xml.data_extraction_rules,
            "full-backup-content" to R.xml.backup_rules,
        )
        sections.forEach { (section, rules) ->
            assertEquals("databases in $section", emptySet<String>(), databases + "troupe.db" - leftBehind(section, "database", rules))
            assertTrue("push.preferences_pb is in a folder $section has to leave out", "datastore" in leftBehind(section, "file", rules))
            assertEquals("settings in $section", setOf("."), leftBehind(section, "sharedpref", rules))
        }
    }
}
