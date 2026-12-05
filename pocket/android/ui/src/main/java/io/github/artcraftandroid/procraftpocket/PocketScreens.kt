package io.github.artcraftandroid.procraftpocket

import io.github.artcraftandroid.procraft.core.GalleryArtwork
import io.github.artcraftandroid.procraft.core.GalleryEntry
import java.io.File

/** What Pocket shows: the gallery, or the artwork in [Canvas.dir] open on the canvas. */
sealed interface PocketScreen {
    data object Gallery : PocketScreen

    data class Canvas(val dir: String) : PocketScreen
}

/** Where back goes from [screen]: from the canvas to the gallery; null from the gallery (the app goes). */
fun backFrom(screen: PocketScreen): PocketScreen? = when (screen) {
    PocketScreen.Gallery -> null
    is PocketScreen.Canvas -> PocketScreen.Gallery
}

/** An artwork as the gallery lists it. */
data class GalleryItem(val dir: String, val name: String, val width: Int, val height: Int, val modifiedMs: Long) {
    val thumbnail: File get() = File(dir, "thumbnail.png")
}

/**
 * The artworks of the gallery's [entries] in their order, a stack's artworks in the stack's place
 * (until the phone gallery's stacks are drawn).
 */
fun galleryItems(entries: List<GalleryEntry>): List<GalleryItem> = entries.flatMap { e ->
    when (e) {
        is GalleryEntry.Artwork -> listOf(item(e.artwork))
        is GalleryEntry.Stack -> e.artworks.map(::item)
    }
}

private fun item(a: GalleryArtwork) = GalleryItem(a.dir, a.name, a.width.toInt(), a.height.toInt(), a.modifiedMs)

/**
 * A new canvas the size of a [width] × [height] pixel screen, upright (the narrow side across) in
 * either turn, at least 1 × 1.
 */
fun screenCanvas(width: Int, height: Int): Pair<Int, Int> =
    minOf(width, height).coerceAtLeast(1) to maxOf(width, height).coerceAtLeast(1)
