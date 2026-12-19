import Darwin
import Foundation

/// Records when the kernel started this process, so scripts/launch_times.py can split
/// "simctl launch to first list" into spawn overhead and in-app time (process start to first list).
enum ProcessStart {
    static func record() {
        var info = kinfo_proc()
        var size = MemoryLayout<kinfo_proc>.stride
        var mib: [Int32] = [CTL_KERN, KERN_PROC, KERN_PROC_PID, getpid()]
        guard sysctl(&mib, u_int(mib.count), &info, &size, nil, 0) == 0 else { return }
        let start = info.kp_proc.p_un.__p_starttime
        let seconds = Double(start.tv_sec) + Double(start.tv_usec) / 1_000_000
        guard let documents = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask).first else { return }
        try? "\(seconds)\n".write(to: documents.appendingPathComponent("process-start.txt"), atomically: true, encoding: .utf8)
    }
}
