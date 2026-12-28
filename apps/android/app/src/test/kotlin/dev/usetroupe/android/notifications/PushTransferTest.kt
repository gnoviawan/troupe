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

/** A new phone gets its own address: the old phone's must not come over in a transfer. */
@RunWith(RobolectricTestRunner::class)
class PushTransferTest {
    private val context: Context = RuntimeEnvironment.getApplication()

    private fun leftBehind(section: String, domain: String): Set<String> = buildSet {
        val xml = context.resources.getXml(R.xml.data_extraction_rules)
        var inside = false
        while (xml.next() != XmlPullParser.END_DOCUMENT) {
            if (xml.name == section) inside = xml.eventType == XmlPullParser.START_TAG
            if (inside && xml.eventType == XmlPullParser.START_TAG && xml.name == "exclude" && xml.getAttributeValue(null, "domain") == domain) {
                add(xml.getAttributeValue(null, "path"))
            }
        }
    }

    @Test
    fun thePushLibrarysAddressesStayOnTheOldPhone() {
        // Opens the library's own database.
        UnifiedPush.getSavedDistributor(context)
        val databases = context.databaseList().toSet()
        assertTrue(databases.isNotEmpty())
        assertEquals(emptySet<String>(), databases - leftBehind("device-transfer", "database"))
        assertTrue("push.preferences_pb is in it", "datastore" in leftBehind("device-transfer", "file"))
    }
}
