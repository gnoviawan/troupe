package dev.usetroupe.android

import android.app.Application
import dev.usetroupe.android.bench.BenchGraph

/**
 * The `benchmark*` and `nonMinified*` build types only: an in-app host with a fixed large
 * transcript instead of real connections (see [BenchGraph]). Never compiled into debug, staging
 * or release.
 */
@Suppress("UNUSED_PARAMETER")
internal fun createAppGraph(app: Application): AppGraph = BenchGraph()
