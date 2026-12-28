package dev.usetroupe.android

import android.content.Intent
import android.content.pm.PackageManager
import androidx.core.net.toUri
import dev.usetroupe.android.ui.BACK_TO_APP
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf

/** The browser's way back after the sign-in to a connector. */
@RunWith(RobolectricTestRunner::class)
class SignInReturnActivityTest {
    private val context = RuntimeEnvironment.getApplication()

    private fun fromBrowser(address: String) = Intent(Intent.ACTION_VIEW, address.toUri()).addCategory(Intent.CATEGORY_BROWSABLE)

    @Test
    fun theAddressOfTheLastPageOpensThisApp() {
        val found = context.packageManager.resolveActivity(fromBrowser(BACK_TO_APP), PackageManager.MATCH_DEFAULT_ONLY)
        assertEquals("dev.usetroupe.android.SignInReturnActivity", found?.activityInfo?.name)
    }

    @Test
    fun itBringsTheAppInFrontAndHandsNothingOn() {
        val activity = Robolectric.buildActivity(SignInReturnActivity::class.java, fromBrowser("$BACK_TO_APP?code=c-1")).create().get()
        val started = shadowOf(activity).nextStartedActivity
        assertEquals("dev.usetroupe.android.MainActivity", started.component?.className)
        assertEquals(Intent.FLAG_ACTIVITY_CLEAR_TOP, started.flags and Intent.FLAG_ACTIVITY_CLEAR_TOP)
        assertNull(started.data)
        assertNull(started.extras)
        assertTrue(activity.isFinishing)
    }
}
