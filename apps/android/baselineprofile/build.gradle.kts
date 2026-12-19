// Generates `:app`'s baseline profile on `nonMinifiedStaging`. CI:
// .github/workflows/android-perf.yml; locally with a device: ./gradlew :app:generateBaselineProfile
plugins {
    alias(libs.plugins.troupe.android.benchmark)
}

baselineProfile {
    // CI starts an emulator itself; no Gradle managed device.
    useConnectedDevices = true
}
