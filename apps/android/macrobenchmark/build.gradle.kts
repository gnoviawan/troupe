// Startup and frame-time benchmarks against `benchmarkStaging` (R8-minified, profileable, the
// in-app benchmark host). CI: .github/workflows/android-perf.yml.
plugins {
    alias(libs.plugins.troupe.android.benchmark)
}
