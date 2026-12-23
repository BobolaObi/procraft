package io.github.artcraftandroid.procraft.canvas

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull

/**
 * Asks [ask] every [pollMs] until it has an answer, for at most [limitMs] by the clock; null if it
 * had none by then. [ask] may block: it runs apart in [scope], so a call that doesn't come back
 * can't hold the wait past its limit (it is left to end by itself, and asks no more).
 */
internal suspend fun <T : Any> askUntil(scope: CoroutineScope, limitMs: Long, pollMs: Long, ask: () -> T?): T? {
    val asking = scope.async(Dispatchers.IO) {
        var answer = ask()
        while (answer == null) {
            delay(pollMs)
            answer = ask()
        }
        answer
    }
    return try {
        withTimeoutOrNull(limitMs) { asking.await() }
    } finally {
        asking.cancel()
    }
}

/**
 * Waits for what an artwork's opening makes on threads of its own: asks [made], off the app's
 * thread, every [pollMs], ten times as seldom once [slowAfterMs] went by (a large artwork on a slow
 * device). True once it is there, false as soon as [open] says the artwork was left.
 */
internal suspend fun awaitMade(pollMs: Long, slowAfterMs: Long, open: () -> Boolean, made: () -> Boolean): Boolean {
    var waited = 0L
    while (open()) {
        if (withContext(Dispatchers.IO) { made() }) return open()
        val pause = if (waited < slowAfterMs) pollMs else pollMs * 10
        delay(pause)
        waited += pause
    }
    return false
}
