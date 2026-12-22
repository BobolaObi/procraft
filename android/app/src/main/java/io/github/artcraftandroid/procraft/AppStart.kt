package io.github.artcraftandroid.procraft

import android.app.Activity
import android.app.ActivityManager
import android.content.ComponentCallbacks2
import android.content.Context
import android.os.Build
import io.github.artcraftandroid.procraft.canvas.pruneExports
import io.github.artcraftandroid.procraft.core.CanvasSessionInterface
import io.github.artcraftandroid.procraft.core.setGpuRecordFolder
import java.io.File

/** What both interfaces do as they start and as the system runs short of memory. */
internal object AppStart {
    /**
     * As an interface starts, its log started, before its model makes the GPU device: what Share and the exports left
     * in the cache a day ago and more goes (#543), and the core learns which graphics backend was being tried (a
     * driver that crashed the app sends this start to the next backend; one that drew is trusted until the app or
     * the system is updated) and how the last runs ended (so does one that crashed them while drawing).
     */
    fun begin(context: Context) {
        val exports = File(context.cacheDir, "exports")
        Thread({ pruneExports(exports, System.currentTimeMillis()) }, "exports prune").start()
        setGpuRecordFolder(context.filesDir.path, installedBuild(context))
        AppLog.toGpuStart(context)
    }

    /** The interface's activity in front, whose watches run (see [inFront]). */
    private val front = Front<Activity>(
        begin = { activity ->
            MainThreadWatch.start()
            // the device's states (thermal, battery saver, input devices, display, window, settings), told as they change
            DeviceWatch.start(activity)
        },
        end = {
            // what waits to be told, with the run's worst moments so far
            runCatching { io.github.artcraftandroid.procraft.core.logAppInBackground() }
            MainThreadWatch.stop()
            DeviceWatch.stop()
        },
    )

    /** [activity] came to the front: a freeze of its thread and the device's states go in the log, in both interfaces alike. */
    fun inFront(activity: Activity) = front.came(activity)

    /** [activity] went out of sight. */
    fun outOfSight(activity: Activity) = front.went(activity)

    /** The app as installed and the system it runs on, as one text: it differs once either is updated. */
    private fun installedBuild(context: Context): String {
        val installed = runCatching { context.packageManager.getPackageInfo(context.packageName, 0).lastUpdateTime }.getOrDefault(0L)
        return "$installed ${Build.FINGERPRINT}"
    }

    /**
     * The system short of memory, or the app out of sight ([level]): it goes in the log with what the app holds (not
     * the interface merely hidden), so that a log shared after the system closed the app says why; and the open
     * [session] lets go of what it keeps only to be quicker. True if the interface should let go of its pictures too.
     */
    @Suppress("DEPRECATION")
    fun trim(context: Context, level: Int, session: CanvasSessionInterface?): Boolean {
        if (level != ComponentCallbacks2.TRIM_MEMORY_UI_HIDDEN) AppLog.memoryWarning(trimLevelSaid(level), availableMb(context))
        return trimSession(level, session)
    }

    /** The system all but out of memory (before Android 14 told as such): in the log, as a trim is. */
    fun lowMemory(context: Context) = AppLog.memoryWarning("low memory", availableMb(context))

    /** The memory the system says is available, MB. */
    private fun availableMb(context: Context): Long {
        val memory = ActivityManager.MemoryInfo()
        context.getSystemService(ActivityManager::class.java)?.getMemoryInfo(memory)
        return memory.availMem shr 20
    }
}

/**
 * What runs while one of the interfaces shows: [begin] as one comes to the front, [end] as it goes. A switch
 * from one to the other brings the new one in before the old one goes, which ends nothing of the new one's.
 */
internal class Front<T : Any>(private val begin: (T) -> Unit, private val end: () -> Unit) {
    private var shown: T? = null

    fun came(one: T) {
        if (shown === one) return
        if (shown != null) end()
        shown = one
        begin(one)
    }

    fun went(one: T) {
        if (shown !== one) return
        shown = null
        end()
    }
}

/** Trims [session] at the system's trim [level]; false while there is memory enough to keep all. */
@Suppress("DEPRECATION")
internal fun trimSession(level: Int, session: CanvasSessionInterface?): Boolean {
    if (level < ComponentCallbacks2.TRIM_MEMORY_RUNNING_LOW) return false
    session?.trimMemory()
    return true
}
