package io.github.artcraftandroid.procraftpocket

import android.app.Application
import android.util.Log
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import io.github.artcraftandroid.procraft.core.ArtworkStore
import io.github.artcraftandroid.procraft.core.CanvasSession
import java.io.File
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull

/**
 * Pocket's state: the gallery of the artworks in the app's own folder, and the artwork open on the
 * canvas, which outlives configuration changes.
 */
class PocketViewModel(app: Application) : AndroidViewModel(app) {
    private val store = ArtworkStore.open(File(app.filesDir, "artworks").path)

    var screen by mutableStateOf<PocketScreen>(PocketScreen.Gallery)
        private set

    var items by mutableStateOf<List<GalleryItem>>(emptyList())
        private set

    /** The open artwork's session, while [screen] is the canvas. */
    var session by mutableStateOf<CanvasSession?>(null)
        private set

    /** Opening or making an artwork: further taps wait. */
    var busy by mutableStateOf(false)
        private set

    /** Completed once the canvas's view has let the open session's window go. */
    private var released = CompletableDeferred<Unit>()

    init {
        refresh()
    }

    fun refresh() {
        viewModelScope.launch {
            items = withContext(Dispatchers.IO) { galleryItems(store.list(null)) }
        }
    }

    /** Makes a new artwork the size of a [screenWidth] × [screenHeight] pixel screen and opens it. */
    fun newCanvas(screenWidth: Int, screenHeight: Int) = start {
        val (w, h) = screenCanvas(screenWidth, screenHeight)
        val dir = store.newFolder(null)
        CanvasSession(w.toUInt(), h.toUInt()) to dir
    }

    fun open(item: GalleryItem) = start {
        CanvasSession.open(item.dir) to item.dir
    }

    private fun start(make: () -> Pair<CanvasSession, String>) {
        if (busy || session != null) return
        busy = true
        viewModelScope.launch {
            val made = withContext(Dispatchers.IO) {
                runCatching(make).onFailure { Log.e(TAG, "opening an artwork", it) }.getOrNull()
            }
            busy = false
            if (made == null) return@launch
            released = CompletableDeferred()
            session = made.first
            screen = PocketScreen.Canvas(made.second)
        }
    }

    /** Back: the canvas saves and goes back to the gallery. False on the gallery (the app goes). */
    fun back(): Boolean {
        val canvas = screen as? PocketScreen.Canvas ?: return false
        val s = session
        val waitFor = released
        screen = backFrom(canvas) ?: PocketScreen.Gallery
        session = null
        if (s != null) {
            viewModelScope.launch {
                withContext(Dispatchers.IO) {
                    runCatching { s.save(canvas.dir) }.onFailure { Log.e(TAG, "saving the artwork", it) }
                }
                // the session goes once its window has (the canvas view leaves with the screen)
                withTimeoutOrNull(RELEASE_WAIT_MS) { waitFor.await() }
                s.close()
                refresh()
            }
        }
        return true
    }

    /** The canvas's view let the session's window go. */
    fun canvasReleased() {
        released.complete(Unit)
    }

    override fun onCleared() {
        val s = session ?: return
        val dir = (screen as? PocketScreen.Canvas)?.dir ?: return
        runCatching { s.save(dir) }.onFailure { Log.e(TAG, "saving the artwork", it) }
    }

    private companion object {
        const val TAG = "ProCraftPocket"
        const val RELEASE_WAIT_MS = 5_000L
    }
}
