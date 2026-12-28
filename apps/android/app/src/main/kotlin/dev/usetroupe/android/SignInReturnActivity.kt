package dev.usetroupe.android

import android.app.Activity
import android.os.Bundle

/**
 * Where the browser goes when the sign-in to a connector is over: it puts the app in front again. Any
 * page can open it, so it reads nothing and hands nothing on.
 */
class SignInReturnActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        startActivity(MainActivity.inFront(this))
        finish()
    }
}
