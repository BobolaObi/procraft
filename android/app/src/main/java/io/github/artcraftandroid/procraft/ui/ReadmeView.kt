package io.github.artcraftandroid.procraft.ui

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Popup
import androidx.compose.ui.window.PopupProperties
import io.github.artcraftandroid.procraft.canvas.StorePicture
import io.github.artcraftandroid.procraft.canvas.StorePictureSize
import io.github.artcraftandroid.procraft.canvas.StorePictures
import io.github.artcraftandroid.procraft.core.ReadmeBlock
import io.github.artcraftandroid.procraft.core.RegistryLine

/** The https page [url] (a plugin's repository) opened in the system's browser; nothing if none can. */
fun openWebPage(context: android.content.Context, url: String) {
    if (!url.startsWith("https://")) return
    runCatching {
        context.startActivity(
            android.content.Intent(android.content.Intent.ACTION_VIEW, android.net.Uri.parse(url)).addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK),
        )
    }
}

/**
 * A plugin's README (or its release's notes) as the plugin store's page shows it, in both
 * interfaces: headings, paragraphs, list items, quotes, code and rules, as the core read them
 * from its Markdown, and its pictures from [pictures] (none: words only). Nothing in it is followed
 * or run. [ink] for its words, [title] for headings, [faint] for quotes' bars, rules and captions,
 * [codeFill] behind code and where a picture is on its way.
 */
@Composable
fun ReadmeView(blocks: List<ReadmeBlock>, ink: Color, title: Color, faint: Color, codeFill: Color, modifier: Modifier = Modifier, pictures: StorePictures? = null) {
    Column(modifier.fillMaxWidth()) {
        for (block in blocks) {
            when (block) {
                is ReadmeBlock.Heading -> Text(
                    block.text,
                    color = title,
                    fontSize = when (block.level.toInt()) { 1 -> 22.sp; 2 -> 19.sp; else -> 17.sp },
                    fontWeight = FontWeight.Bold,
                    modifier = Modifier.padding(top = 12.dp, bottom = 6.dp),
                )
                is ReadmeBlock.Paragraph -> Text(block.text, color = ink, fontSize = 15.sp, modifier = Modifier.padding(bottom = 8.dp))
                is ReadmeBlock.Item -> Row(Modifier.padding(start = (block.depth.toInt() * 16).dp, bottom = 4.dp)) {
                    Text(block.number?.let { "$it." } ?: "•", color = ink, fontSize = 15.sp, modifier = Modifier.width(24.dp))
                    Text(block.text, color = ink, fontSize = 15.sp)
                }
                is ReadmeBlock.Quote -> Row(Modifier.padding(bottom = 8.dp)) {
                    Box(Modifier.width(3.dp).height(20.dp).background(faint))
                    Text(block.text, color = ink, fontSize = 15.sp, modifier = Modifier.padding(start = 10.dp))
                }
                is ReadmeBlock.Code -> Box(
                    Modifier.fillMaxWidth().padding(bottom = 8.dp).clip(RoundedCornerShape(8.dp)).background(codeFill)
                        .horizontalScroll(rememberScrollState()).padding(10.dp),
                ) {
                    Text(block.text, color = ink, fontSize = 13.sp, fontFamily = FontFamily.Monospace, softWrap = false)
                }
                ReadmeBlock.Rule -> Box(Modifier.fillMaxWidth().padding(vertical = 8.dp).height(1.dp).background(faint))
                is ReadmeBlock.Picture -> pictures?.let { ReadmePicture(block, it, faint, codeFill) }
            }
        }
    }
}

/** A README's picture, no wider than the page or than it is, and its caption under it; tapped, it shows over the window. One that can't be had isn't there. */
@Composable
private fun ReadmePicture(block: ReadmeBlock.Picture, pictures: StorePictures, faint: Color, fill: Color) {
    LaunchedEffect(block.address) { pictures.want(block.address, StorePictureSize.PAGE) }
    val shape = RoundedCornerShape(10.dp)
    when (val picture = pictures.at(block.address, StorePictureSize.PAGE)) {
        StorePicture.Missing -> return
        StorePicture.Coming -> Box(Modifier.padding(top = 4.dp).fillMaxWidth().aspectRatio(1.6f).clip(shape).background(fill))
        is StorePicture.Here -> Image(
            picture.image,
            contentDescription = block.caption.ifBlank { null },
            modifier = Modifier.padding(top = 4.dp).widthIn(max = picture.image.width.dp).heightIn(max = 420.dp)
                .aspectRatio(picture.image.width.toFloat() / picture.image.height).clip(shape).clickable { pictures.open(block.address) },
        )
    }
    Text(block.caption, color = faint, fontSize = 13.sp, modifier = Modifier.padding(top = 4.dp, bottom = 12.dp))
}

/** The picture on a plugin's card in Browse, filling its place ([fill] until it is here), asked for once the card is in sight. */
@Composable
fun StoreCardPicture(address: String, pictures: StorePictures, fill: Color, modifier: Modifier = Modifier) {
    var seen by remember(address) { mutableStateOf(false) }
    LaunchedEffect(address, seen) { if (seen) pictures.want(address, StorePictureSize.CARD) }
    Box(
        modifier.size(112.dp, 70.dp).clip(RoundedCornerShape(10.dp)).background(fill)
            .onGloballyPositioned { if (!seen && !it.boundsInWindow().isEmpty) seen = true },
    ) {
        (pictures.at(address, StorePictureSize.CARD) as? StorePicture.Here)?.let {
            Image(it.image, contentDescription = null, contentScale = ContentScale.Crop, modifier = Modifier.matchParentSize())
        }
    }
}

/** The picture opened on a plugin's page, as large as the window takes it; a tap or Back closes it. */
@Composable
fun StorePictureOver(pictures: StorePictures) {
    val address = pictures.opened ?: return
    // (the page's own until it is read larger)
    val picture = listOf(StorePictureSize.WINDOW, StorePictureSize.PAGE).firstNotNullOfOrNull { pictures.at(address, it) as? StorePicture.Here }
    Popup(Alignment.Center, onDismissRequest = pictures::close, properties = PopupProperties(focusable = true)) {
        Box(
            Modifier.fillMaxSize().background(Color(0xE6000000)).testTag("store-picture-over")
                .clickable(remember { MutableInteractionSource() }, indication = null, onClick = pictures::close).padding(24.dp),
            contentAlignment = Alignment.Center,
        ) {
            picture?.let { Image(it.image, contentDescription = null, modifier = Modifier.fillMaxSize()) }
        }
    }
}

/** A line of a plugin's page as it reads: its label in [ink], and what it says after it in [link], if it opens a page. */
internal fun pageLine(line: RegistryLine, ink: Color, link: Color?): AnnotatedString = buildAnnotatedString {
    withStyle(SpanStyle(color = ink)) { append(line.label) }
    withStyle(SpanStyle(color = link ?: ink)) { append(line.value) }
}
