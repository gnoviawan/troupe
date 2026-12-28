package dev.usetroupe.android.notifications

import android.os.PowerManager
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.shadows.ShadowPowerManager

@RunWith(RobolectricTestRunner::class)
class KeepAwakeTest {
    @Test
    fun thePhoneIsHeldAwakeUntilTheMessageIsDone() {
        val awake = KeepAwake(RuntimeEnvironment.getApplication())
        val lock: PowerManager.WakeLock = ShadowPowerManager.getLatestWakeLock()
        assertTrue(lock.isHeld)
        awake.close()
        assertFalse(lock.isHeld)
        // Android's own time limit may have let it go before.
        awake.close()
    }
}
