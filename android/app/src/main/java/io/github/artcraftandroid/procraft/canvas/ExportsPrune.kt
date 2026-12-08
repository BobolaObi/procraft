package io.github.artcraftandroid.procraft.canvas

import java.io.File

/** How long what Share, exports and the log leave in the cache's exports folder stays: a day. */
const val EXPORTS_KEPT_MS = 24L * 60 * 60 * 1000

/**
 * What Share, the exports and the shared log left in [dir] (the cache's exports folder) goes once
 * nothing in it has changed for [keptMs] before [nowMs]: each file or folder at its top as a whole.
 * The clipboard's copy stays, as a paste may still read it. Returns the bytes freed.
 */
internal fun pruneExports(dir: File, nowMs: Long, keptMs: Long = EXPORTS_KEPT_MS): Long {
    var freed = 0L
    for (entry in dir.listFiles().orEmpty()) {
        if (entry.name == "clipboard") continue
        val files = entry.walkTopDown().filter { it.isFile }.toList()
        val newest = (files.map { it.lastModified() } + entry.lastModified()).max()
        if (nowMs - newest < keptMs) continue
        val bytes = files.sumOf { it.length() }
        if (entry.deleteRecursively()) freed += bytes
    }
    return freed
}
