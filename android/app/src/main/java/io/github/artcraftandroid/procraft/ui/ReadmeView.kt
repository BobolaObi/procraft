package io.github.artcraftandroid.procraft.ui

import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.geometry.lerp
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.drawscope.withTransform
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.withLink
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.unit.toSize
import io.github.artcraftandroid.procraft.canvas.StorePicture
import io.github.artcraftandroid.procraft.canvas.StorePictureSize
import io.github.artcraftandroid.procraft.canvas.StorePictures
import io.github.artcraftandroid.procraft.core.ReadmeBlock
import io.github.artcraftandroid.procraft.core.ReadmeRun
import io.github.artcraftandroid.procraft.core.RegistryLine

/** Whether [url] is a web page's address, http or https: all a plugin's page opens. */
fun isWebPage(url: String): Boolean = listOf("https://", "http://").any { url.startsWith(it, ignoreCase = true) && url.length > it.length }

/** The web page [url] opened in the system's browser; nothing if it isn't one ([isWebPage]), or none can. */
fun openWebPage(context: android.content.Context, url: String) {
    if (!isWebPage(url)) return
    runCatching {
        context.startActivity(
            android.content.Intent(android.content.Intent.ACTION_VIEW, android.net.Uri.parse(url)).addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK),
        )
    }
}

/**
 * A plugin's README (or its release's notes) as the plugin store's page shows it, in both
 * interfaces: headings, paragraphs, list items, quotes, code and rules, as the core read them
 * from its Markdown, with bold, italic and code words and links (web pages alone, opened in the
 * system's browser), and its pictures from [pictures] (none: words only). Nothing in it is run.
 * [ink] for its words, [faint] for quotes' bars, rules and captions, [link] for links, [codeFill]
 * behind code and where a picture is on its way.
 */
@Composable
fun ReadmeView(blocks: List<ReadmeBlock>, ink: Color, faint: Color, link: Color, codeFill: Color, modifier: Modifier = Modifier, pictures: StorePictures? = null) {
    val context = LocalContext.current
    val said = { words: List<ReadmeRun> -> readmeWords(words, link, codeFill) { openWebPage(context, it) } }
    Column(modifier.fillMaxWidth()) {
        for (block in blocks) {
            when (block) {
                is ReadmeBlock.Heading -> {
                    val size = when (block.level.toInt()) { 1 -> 25; 2 -> 21; 3 -> 18; else -> 16 }
                    Text(said(block.words), color = ink, fontSize = size.sp, lineHeight = (size * 1.25f).sp, fontWeight = FontWeight.Bold, modifier = Modifier.padding(top = 12.dp, bottom = 10.dp))
                }
                is ReadmeBlock.Paragraph -> Words(said(block.words), ink, Modifier.padding(bottom = 12.dp))
                is ReadmeBlock.Item -> Row(Modifier.padding(start = (block.depth.toInt() * 22).dp, bottom = 6.dp)) {
                    Words(AnnotatedString(block.number?.let { "$it." } ?: "•"), if (block.number == null) faint else ink, Modifier.widthIn(min = 22.dp).padding(end = 6.dp))
                    Words(said(block.words), ink)
                }
                is ReadmeBlock.Quote -> Row(Modifier.padding(bottom = 12.dp).height(IntrinsicSize.Min)) {
                    Box(Modifier.width(3.dp).fillMaxHeight().background(faint))
                    Words(said(block.words), ink, Modifier.padding(start = 12.dp))
                }
                is ReadmeBlock.Code -> Box(
                    Modifier.fillMaxWidth().padding(top = 2.dp, bottom = 14.dp).clip(RoundedCornerShape(8.dp)).background(codeFill)
                        .horizontalScroll(rememberScrollState()).padding(12.dp),
                ) {
                    Text(block.text, color = ink, fontSize = 13.sp, lineHeight = 19.sp, fontFamily = FontFamily.Monospace, softWrap = false)
                }
                ReadmeBlock.Rule -> Box(Modifier.fillMaxWidth().padding(top = 8.dp, bottom = 20.dp).height(1.dp).background(faint.copy(alpha = 0.3f)))
                is ReadmeBlock.Picture -> pictures?.let { ReadmePicture(block, it, faint, codeFill) }
            }
        }
    }
}

@Composable
private fun Words(words: AnnotatedString, ink: Color, modifier: Modifier = Modifier) = Text(words, color = ink, fontSize = 15.sp, lineHeight = 23.sp, modifier = modifier)

/** A README's [words] in their styles: links in [link], underlined, each given to [onOpen] when tapped; code on [codeFill]. */
fun readmeWords(words: List<ReadmeRun>, link: Color, codeFill: Color, onOpen: (String) -> Unit): AnnotatedString = buildAnnotatedString {
    for (run in words) {
        val style = SpanStyle(
            fontWeight = if (run.bold) FontWeight.Bold else null,
            fontStyle = if (run.italic) FontStyle.Italic else null,
            fontFamily = if (run.code) FontFamily.Monospace else null,
            background = if (run.code) codeFill else Color.Unspecified,
        )
        val address = run.link?.takeIf(::isWebPage)
        if (address == null) {
            withStyle(style) { append(run.text) }
        } else {
            val shown = style.merge(SpanStyle(color = link, textDecoration = TextDecoration.Underline))
            withLink(LinkAnnotation.Clickable(address, TextLinkStyles(shown)) { onOpen(address) }) { append(run.text) }
        }
    }
}

/** A README's picture, as wide as the page if it is that large, and its caption under it; tapped, it shows over the window. One that can't be had isn't there. */
@Composable
private fun ReadmePicture(block: ReadmeBlock.Picture, pictures: StorePictures, faint: Color, fill: Color) {
    LaunchedEffect(block.address) { pictures.want(block.address, StorePictureSize.PAGE) }
    val waited = remember(block.address) { booleanArrayOf(false) }
    when (val picture = pictures.at(block.address, StorePictureSize.PAGE)) {
        StorePicture.Missing -> return
        StorePicture.Coming -> {
            waited[0] = true
            Box(Modifier.padding(top = 4.dp).fillMaxWidth().aspectRatio(1.6f).background(fill))
        }
        is StorePicture.Here -> {
            // (not among what is laid out anew as it moves: read only as it is opened and closed)
            val here = remember { arrayOfNulls<LayoutCoordinates>(1) }
            val place = { here[0]?.takeIf { it.isAttached }?.let { Rect(it.positionInWindow(), it.size.toSize()) } }
            Image(
                picture.image,
                contentDescription = block.caption.ifBlank { null },
                modifier = Modifier.padding(top = 4.dp).comesIn(waited[0]).widthIn(max = picture.image.width.dp).fillMaxWidth()
                    .aspectRatio(picture.image.width.toFloat() / picture.image.height).onGloballyPositioned { here[0] = it }
                    // (over the window, it isn't on its page)
                    .graphicsLayer { alpha = if (pictures.lifted == block.address) 0f else 1f }
                    .clickable(remember { MutableInteractionSource() }, indication = null) { pictures.open(block.address, place) },
            )
        }
    }
    if (block.caption.isNotBlank()) Text(block.caption, color = faint, fontSize = 13.sp, modifier = Modifier.padding(top = 6.dp))
    Spacer(Modifier.height(16.dp))
}

/** The picture opened on a plugin's page, grown from its place there to as large as the window takes it, as an artwork is opened; a tap or Back returns it. */
@Composable
fun StorePictureOver(pictures: StorePictures) {
    val opened = pictures.opened
    val out = remember { Animatable(0f) }
    LaunchedEffect(opened != null) {
        out.animateTo(if (opened != null) 1f else 0f, if (opened != null) Motion.galleryOpen() else Motion.galleryClose())
        if (opened == null) pictures.landed()
    }
    // (the page's own until it is read larger; kept as it goes back)
    val shown = remember { arrayOfNulls<ImageBitmap>(1) }
    if (opened != null) shown[0] = listOf(StorePictureSize.WINDOW, StorePictureSize.PAGE).firstNotNullOfOrNull { (pictures.at(opened, it) as? StorePicture.Here)?.image }
    val up by remember { derivedStateOf { out.value > 0f } }
    if (opened == null && (pictures.lifted == null || !up)) return
    val picture = shown[0]
    val here = remember { arrayOfNulls<LayoutCoordinates>(1) }
    Box(
        Modifier.fillMaxSize().testTag("store-picture-over").onGloballyPositioned { here[0] = it }
            .clickable(remember { MutableInteractionSource() }, indication = null, onClick = pictures::close).drawBehind {
                val p = out.value
                drawRect(Color.Black, alpha = 0.9f * p)
                if (picture == null) return@drawBehind
                val full = pictureFull(picture.width, picture.height, size, 24.dp.toPx())
                // (none on its page now, the page turned meanwhile: it fades where it is)
                val from = pictures.place()?.let { at -> here[0]?.takeIf { it.isAttached }?.let { at.translate(-it.positionInWindow()) } }
                val at = if (from == null) full else lerp(from, full, p)
                withTransform({
                    translate(at.left, at.top)
                    scale(at.width / picture.width, at.height / picture.height, Offset.Zero)
                }) { drawImage(picture, alpha = if (from == null) p else 1f) }
            },
    )
}

/** Where a picture of [width] by [height] stands in [room], as large as it goes [edge] clear of its sides. */
internal fun pictureFull(width: Int, height: Int, room: Size, edge: Float): Rect {
    val (w, h) = (room.width - 2 * edge).coerceAtLeast(1f) to (room.height - 2 * edge).coerceAtLeast(1f)
    val k = minOf(w / width.coerceAtLeast(1), h / height.coerceAtLeast(1))
    return Rect(Offset((room.width - width * k) / 2f, (room.height - height * k) / 2f), Size(width * k, height * k))
}

/** Fades in as it comes, where what stood here before made way for it ([after]). */
@Composable
internal fun Modifier.comesIn(after: Boolean): Modifier {
    val fade = remember { Animatable(if (after) 0f else 1f) }
    LaunchedEffect(Unit) { fade.animateTo(1f, Motion.contentIn()) }
    return graphicsLayer { alpha = fade.value }
}

/** A line of a plugin's page as it reads: its label in [ink], and what it says after it in [link], underlined, if it opens a page. */
fun pageLine(line: RegistryLine, ink: Color, link: Color?): AnnotatedString = buildAnnotatedString {
    withStyle(SpanStyle(color = ink)) { append(line.label) }
    withStyle(if (link != null) SpanStyle(color = link, textDecoration = TextDecoration.Underline) else SpanStyle(color = ink)) { append(line.value) }
    withStyle(SpanStyle(color = ink)) { append(line.after) }
}
