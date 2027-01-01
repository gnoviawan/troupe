package dev.usetroupe.android.core.design

import kotlin.concurrent.Volatile
import kotlin.native.runtime.GC
import kotlin.native.runtime.NativeRuntimeApi
import kotlinx.cinterop.alloc
import kotlinx.cinterop.convert
import kotlinx.cinterop.memScoped
import kotlinx.cinterop.ptr
import kotlinx.cinterop.reinterpret
import kotlinx.cinterop.sizeOf
import kotlinx.cinterop.value
import platform.darwin.DISPATCH_TIME_FOREVER
import platform.darwin.QOS_CLASS_USER_INTERACTIVE
import platform.darwin.TASK_VM_INFO
import platform.darwin.dispatch_async
import platform.darwin.dispatch_get_global_queue
import platform.darwin.dispatch_semaphore_create
import platform.darwin.dispatch_semaphore_signal
import platform.darwin.dispatch_semaphore_wait
import platform.darwin.integer_tVar
import platform.darwin.mach_msg_type_number_tVar
import platform.darwin.mach_task_self_
import platform.darwin.task_info
import platform.darwin.task_vm_info_data_t
import platform.posix.usleep

@Volatile
private var watching = false

/** What [work] gives, and the most memory it held at once over what was there before. iOS ends an app by this number. */
@OptIn(NativeRuntimeApi::class)
internal fun <T> memoryOf(work: () -> T): Pair<T, Long> {
    GC.collect()
    val before = footprint()
    var most = before
    val over = dispatch_semaphore_create(0)
    watching = true
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INTERACTIVE.convert(), 0u)) {
        while (watching) {
            most = maxOf(most, footprint())
            usleep(500u)
        }
        dispatch_semaphore_signal(over)
    }
    val result = try {
        work()
    } finally {
        watching = false
        dispatch_semaphore_wait(over, DISPATCH_TIME_FOREVER)
    }
    return result to most - before
}

private fun footprint(): Long = memScoped {
    val info = alloc<task_vm_info_data_t>()
    val count = alloc<mach_msg_type_number_tVar>()
    count.value = (sizeOf<task_vm_info_data_t>() / sizeOf<integer_tVar>()).convert()
    task_info(mach_task_self_, TASK_VM_INFO.convert(), info.ptr.reinterpret(), count.ptr)
    info.phys_footprint.toLong()
}
