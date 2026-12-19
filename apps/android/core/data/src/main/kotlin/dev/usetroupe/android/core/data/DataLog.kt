package dev.usetroupe.android.core.data

import android.util.Log

/**
 * Boundary and failure logs for this module. Messages never carry a token, a credential, a
 * host key or any other secret: callers pass what failed, not what it contained.
 */
internal object DataLog {
    private const val TAG = "TroupeData"

    fun warn(message: String, throwable: Throwable? = null) {
        if (throwable == null) Log.w(TAG, message) else Log.w(TAG, message, throwable)
    }
}
