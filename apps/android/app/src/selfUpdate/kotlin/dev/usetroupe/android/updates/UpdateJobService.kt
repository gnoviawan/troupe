package dev.usetroupe.android.updates

import android.app.job.JobParameters
import android.app.job.JobService
import dev.usetroupe.android.TroupeApplication
import kotlinx.coroutines.Job
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.launch

/** The phone has a moment for the updates of this app. */
class UpdateJobService : JobService() {
    private val scope = MainScope()
    private val running = HashMap<Int, Job>()

    override fun onStartJob(params: JobParameters): Boolean {
        val updater = (application as TroupeApplication).updates as Updater
        running[params.jobId] = scope.launch {
            updater.byItself()
            jobFinished(params, false)
        }
        return true
    }

    /** The phone wants its moment back. The next time in the plan is soon enough. */
    override fun onStopJob(params: JobParameters): Boolean {
        running.remove(params.jobId)?.cancel()
        return false
    }
}
