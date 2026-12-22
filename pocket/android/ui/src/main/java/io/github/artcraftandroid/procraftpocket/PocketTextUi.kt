package io.github.artcraftandroid.procraftpocket

import io.github.artcraftandroid.procraft.tr
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraintsScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.calculateEndPadding
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.graphics.ClipOp
import androidx.compose.ui.graphics.drawscope.clipPath
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.artcraftandroid.procraft.core.TextAlignment
import io.github.artcraftandroid.procraft.core.TextInfo
import io.github.artcraftandroid.procraft.core.TextStyleChange
import io.github.artcraftandroid.procraft.core.textBox
import io.github.artcraftandroid.procraft.core.textCaret
import io.github.artcraftandroid.procraft.core.textIndexFromUtf16
import io.github.artcraftandroid.procraft.ui.PcIcons

/** The text editor's colours: the light ones as measured on the phone, the dark ones Pocket's dark sheets'. */
data class TextColors(
    val sheet: Color, val button: Color, val glyph: Color, val segmentTrack: Color, val segmentInk: Color,
    val list: Color, val styleList: Color, val card: Color, val cardTop: Color, val track: Color, val ink: Color,
    val alignTrack: Color, val toggleOff: Color, val menu: Color, val menuRim: Color, val menuInk: Color,
    val menuLine: Color, val menuDisc: Color,
)

val TextLight = TextColors(
    sheet = Color(0xFFECEFF0), button = Color(0xFFE4E6E7), glyph = Color(0xFF090909), segmentTrack = Color(0xFFDEE0E1),
    segmentInk = Color(0xFF393939), list = Color(0xFFE0E0E2), styleList = Color(0xFFE1E1E1), card = Color(0xFFE0E0E2),
    cardTop = Color(0xFFE9E9E9), track = Color(0xFFD7D7D7), ink = Color(0xFF000000), alignTrack = Color(0xFFD9D9D9),
    toggleOff = Color(0xFFDFDFDF), menu = Color(0xFFEBEDEE), menuRim = Color(0xFFFEFEFE), menuInk = Color(0xFF161819),
    menuLine = Color(0xFFC9CBCC), menuDisc = Color(0xFFE1E3E4),
)

val TextDark = TextColors(
    sheet = Color(0xFF383838), button = Color(0xFF4C4C4C), glyph = Color(0xFFC7C7C7), segmentTrack = Color(0xFF303030),
    segmentInk = Color(0xFFA8A8A8), list = Color(0xFF303030), styleList = Color(0xFF2E2E2E), card = Color(0xFF303030),
    cardTop = Color(0xFF303030), track = Color(0xFF414141), ink = Color(0xFFE6E6E6), alignTrack = Color(0xFF2A2A2A),
    toggleOff = Color(0xFF3A3A3A), menu = Color(0xFF2C2C2E), menuRim = Color(0xFF3A3A3C), menuInk = Color(0xFFF2F2F2),
    menuLine = Color(0xFF48484A), menuDisc = Color(0xFF3A3A3C),
)

@Composable
fun textColors(): TextColors = if (LocalPocketColors.current.light) TextLight else TextDark

/** A side's dot (a white ring round a blue middle), how near a finger takes it, and a run of taps' reach. */
private val DotOuter = 4.75.dp
private val DotInner = 3.4.dp
private val SideReach = 22.dp
private val TapsReach = 100.dp

/** Fingers tapped outside the box this quickly (ms) undo (two) or redo (three), as on the canvas. */
private const val EditTapMs = 300L

/**
 * Text being edited, over the canvas: its box (a thin blue line, a dot at each side's middle that
 * a drag moves), the caret or the letters chosen, the hidden field the keyboard types into and the
 * edit menu. A tap outside the box ends the edit, keeping it; a drag inside moves the text.
 */
@Composable
fun TextEditLayer(vm: PocketViewModel) {
    val t = vm.text
    val info = t.info ?: return
    val s = vm.session ?: return
    val c = LocalPocketColors.current
    // the text's own space on the window: where a transform left it, through the view
    val m = remember(info, vm.viewTick, t.matrix) { t.onWindow(s.viewMatrix()) }
    val matrix by rememberUpdatedState(m)
    val box = remember(info, m) { windowBox(textBox(info), m) }
    val boxNow by rememberUpdatedState(box)
    val focus = remember { FocusRequester() }
    val keyboard = LocalSoftwareKeyboardController.current
    val taps = remember { IntArray(1) }
    val lastUp = remember { LongArray(1) }
    val lastAt = remember { arrayOf(Offset.Zero) }
    fun touchedText() {
        if (t.styleOpen) return
        t.keyboard = true
        runCatching { focus.requestFocus() }
        keyboard?.show()
    }
    Box(
        Modifier.fillMaxSize().pointerInput(t) {
            awaitEachGesture {
                val down = awaitFirstDown()
                fun tapped(upAt: Long) {
                    if (upAt - down.uptimeMillis > viewConfiguration.longPressTimeoutMillis) return
                    taps[0] = tapsInRow(taps[0], lastUp[0], lastAt[0], down.uptimeMillis, down.position, viewConfiguration.doubleTapTimeoutMillis, TapsReach.toPx())
                    lastUp[0] = upAt
                    lastAt[0] = down.position
                    t.tap(down.position, taps[0], matrix)
                }
                t.sideAt(down.position, SideReach.toPx())?.let { side ->
                    down.consume()
                    var dragging = false
                    var upAt: Long? = null
                    while (true) {
                        val ch = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: break
                        if (!dragging && (ch.position - down.position).getDistance() > viewConfiguration.touchSlop) dragging = t.beginSide(side, down.position)
                        if (dragging) t.dragSide(ch.position)
                        ch.consume()
                        if (!ch.pressed) {
                            upAt = ch.uptimeMillis
                            break
                        }
                    }
                    if (dragging) t.endSide() else {
                        touchedText()
                        upAt?.let { tapped(it) }
                    }
                    return@awaitEachGesture
                }
                val b = boxNow
                if (b == null || !b.contains(down.position)) {
                    var most = 1
                    var moved = false
                    var last = down.uptimeMillis
                    val from = mutableMapOf(down.id to down.position)
                    while (true) {
                        val e = awaitPointerEvent()
                        most = maxOf(most, e.changes.count { it.pressed })
                        for (ch in e.changes) {
                            val at = from.getOrPut(ch.id) { ch.position }
                            moved = moved || (ch.position - at).getDistance() > viewConfiguration.touchSlop
                            last = maxOf(last, ch.uptimeMillis)
                        }
                        if (e.changes.none { it.pressed }) break
                    }
                    val quick = !moved && last - down.uptimeMillis <= EditTapMs
                    when {
                        most == 1 -> t.end(true)
                        most == 2 && quick -> vm.undo()
                        most >= 3 && quick -> vm.redo()
                    }
                    return@awaitEachGesture
                }
                touchedText()
                var at = down.position
                var moving = false
                while (true) {
                    val ch = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: break
                    if (!ch.pressed) {
                        if (!moving) tapped(ch.uptimeMillis)
                        break
                    }
                    moving = moving || (ch.position - down.position).getDistance() > viewConfiguration.touchSlop
                    if (moving) {
                        t.move(at, ch.position, matrix)
                        at = ch.position
                    }
                    ch.consume()
                }
            }
        },
    )
    TextBoxDrawing(info, t.field.selection.min, t.field.selection.max, m, c.accent)
    // the hidden field stands under the status bar's foot: the window pans to bring a focused field's
    // caret into view, and one at the window's top would push the whole screen down by the bar; its
    // letters so small that the caret's line stays inside it (HiddenFieldSize)
    val fieldTop = WindowInsets.statusBars.asPaddingValues().calculateTopPadding() + 1.dp
    BasicTextField(
        t.field, t::changeField,
        Modifier.offset(y = fieldTop).size(HiddenFieldSize.Tall).alpha(0f).focusRequester(focus),
        textStyle = androidx.compose.ui.text.TextStyle(fontSize = HiddenFieldSize.Font, lineHeight = HiddenFieldSize.Font),
    )
    // the edit over, the keyboard goes with it
    androidx.compose.runtime.DisposableEffect(Unit) { onDispose { keyboard?.hide() } }
    LaunchedEffect(t.styleOpen, t.keyboard) {
        if (t.styleOpen || !t.keyboard) keyboard?.hide() else {
            runCatching { focus.requestFocus() }
            keyboard?.show()
        }
    }
    if (t.menu && !t.styleOpen && box != null) {
        val density = LocalDensity.current.density
        val dp = androidx.compose.ui.geometry.Rect(box.left / density, box.top / density, box.right / density, box.bottom / density)
        val safeTop = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
        androidx.compose.foundation.layout.BoxWithConstraints(Modifier.fillMaxSize()) {
            val (x, y) = textMenuOrigin(dp, maxWidth, safeTop)
            EditMenu(vm, Modifier.offset(x, y))
        }
    }
}

/** The ring around chosen letters: #3290FE as read on white (lighter than the blue of the buttons), in both interfaces. */
val TextRing = Color(0xFF3290FE)

/** The light sheet's Done: a deeper blue than the segments' (#0081F5, as the tool cards' Done). */
val TextDone = Color(0xFF0081F5)

/** The box, its side dots and the caret, or the chosen letters ringed with a handle at each end. */
@Composable
private fun TextBoxDrawing(info: TextInfo, selStart: Int, selEnd: Int, m: List<Float>, accent: Color) {
    val length = info.text.length
    val (start, end) = selStart.coerceIn(0, length) to selEnd.coerceIn(0, length)
    val corners = remember(info, m) {
        val b = textBox(info)
        if (b.size < 4) emptyList() else listOf(Offset(b[0], b[1]), Offset(b[0] + b[2], b[1]), Offset(b[0] + b[2], b[1] + b[3]), Offset(b[0], b[1] + b[3])).map { canvasToWindow(it.x, it.y, m) }
    }
    fun caret(i: Int): List<Float> = runCatching { textCaret(info, textIndexFromUtf16(info.text, i.toUInt())) }.getOrDefault(emptyList())
    val first = remember(info, start) { caret(start) }
    val last = remember(info, end) { caret(end) }
    val ring = remember(info, start, end) {
        if (info.vertical || start == end) null
        else runCatching {
            io.github.artcraftandroid.procraft.core.drawChosenTextPhone(info, textIndexFromUtf16(info.text, start.toUInt()), textIndexFromUtf16(info.text, end.toUInt()), TextRing.toArgb().toUInt())
        }.getOrNull()?.let { p ->
            val w = p.width.toLong()
            val h = p.height.toLong()
            if (w < 1 || h < 1 || w * h * 4 != p.rgba.size.toLong()) null
            else runCatching {
                val bmp = android.graphics.Bitmap.createBitmap(w.toInt(), h.toInt(), android.graphics.Bitmap.Config.ARGB_8888)
                bmp.copyPixelsFromBuffer(java.nio.ByteBuffer.wrap(p.rgba))
                Triple(bmp, p.x.toFloat(), p.y.toFloat())
            }.getOrNull()
        }
    }
    Canvas(Modifier.fillMaxSize()) {
        if (corners.size < 4) return@Canvas
        val path = Path().apply {
            moveTo(corners[0].x, corners[0].y)
            corners.drop(1).forEach { lineTo(it.x, it.y) }
            close()
        }
        drawPath(path, accent, style = Stroke(1.dp.toPx()))
        for (side in listOf((corners[0] + corners[3]) / 2f, (corners[1] + corners[2]) / 2f)) {
            drawCircle(Color.White, DotOuter.toPx(), side)
            drawCircle(accent, DotInner.toPx(), side)
        }
        if (info.vertical) return@Canvas
        fun at(c: List<Float>, bottom: Boolean): Offset? = if (c.size < 3) null else canvasToWindow(c[0], if (bottom) c[2] else c[1], m)
        if (start == end) {
            val top = at(first, false) ?: return@Canvas
            val bottom = at(first, true) ?: return@Canvas
            drawLine(accent, top, bottom, 2.dp.toPx())
            return@Canvas
        }
        ring?.let { (bmp, x, y) ->
            drawIntoCanvas { cv ->
                val n = cv.nativeCanvas
                n.save()
                n.concat(android.graphics.Matrix().apply { setValues(floatArrayOf(m[0], m[2], m[4], m[1], m[3], m[5], 0f, 0f, 1f)) })
                n.drawBitmap(bmp, x, y, android.graphics.Paint(android.graphics.Paint.FILTER_BITMAP_FLAG))
                n.restore()
            }
        }
        val aTop = at(first, false) ?: return@Canvas
        val aBottom = at(first, true) ?: return@Canvas
        val bTop = at(last, false) ?: return@Canvas
        val bBottom = at(last, true) ?: return@Canvas
        val h = TextHandleSize
        for ((top, bottom, isFirst) in listOf(Triple(aTop, aBottom, true), Triple(bTop, bBottom, false))) {
            val (from, to, dot) = handleAt(top, bottom, isFirst, h.Bar.toPx(), h.Dot.toPx())
            drawLine(accent, from, to, h.Width.toPx())
            drawCircle(accent, h.Dot.toPx(), dot)
        }
    }
}

/** The edit menu over the text: Edit style, Cut, Copy, Paste and a disc to the next page (Select All). */
@Composable
private fun EditMenu(vm: PocketViewModel, modifier: Modifier) {
    val t = vm.text
    val k = textColors()
    val shape = SmoothCornerShape(TextMenuSize.Tall / 2)
    Row(
        modifier.height(TextMenuSize.Tall).shadow(8.dp, shape).clip(shape).background(k.menu).border(1.dp, k.menuRim, shape).pointerInput(Unit) { detectTapGestures { } },
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (t.menuPage == 0) {
            val acts = listOf({ t.openStyle() }, { t.copy(cut = true) }, { t.copy(cut = false) }, { t.paste() })
            Spacer(Modifier.width(TextMenuSize.Pad))
            TEXT_MENU_ITEMS.forEachIndexed { i, name ->
                if (i > 0) Box(Modifier.width(1.dp).height(19.dp).background(k.menuLine))
                Box(Modifier.width(TEXT_MENU_WIDTHS[i] - if (i > 0) 1.dp else 0.dp).fillMaxHeight().clickable(onClick = acts[i]), contentAlignment = Alignment.Center) {
                    Text(name, color = k.menuInk, fontSize = TextMenuSize.Font, maxLines = 1)
                }
            }
            MenuDisc(PcIcons.ChevronRight, tr("Forward"), k, Modifier.padding(end = TextMenuSize.Pad)) { t.menuPage = 1 }
        } else {
            MenuDisc(PcIcons.ChevronLeft, tr("Back"), k, Modifier.padding(start = TextMenuSize.Pad)) { t.menuPage = 0 }
            Box(Modifier.width(110.dp).fillMaxHeight().clickable { t.selectAll() }, contentAlignment = Alignment.Center) {
                Text(tr("Select All"), color = k.menuInk, fontSize = TextMenuSize.Font, maxLines = 1)
            }
            Spacer(Modifier.width(TextMenuSize.Pad))
        }
    }
}

@Composable
private fun MenuDisc(icon: ImageVector, name: String, k: TextColors, modifier: Modifier, onClick: () -> Unit) {
    Box(modifier.size(TextMenuSize.Forward).clip(CircleShape).background(k.menuDisc).clickable(onClick = onClick), contentAlignment = Alignment.Center) {
        Icon(icon, name, Modifier.size(22.dp), tint = k.menuInk)
    }
}

/**
 * Edit style's sheet, in the keyboard's place: Cancel, the keyboard back, Import and Done along
 * its top; Typeface, Design and Attributes switched under them. Its grabber pulls it up a step,
 * or down (back to the keyboard).
 */
@Composable
fun BoxWithConstraintsScope.TextStyleSheet(vm: PocketViewModel) {
    val t = vm.text
    val info = t.info ?: return
    if (!t.styleOpen) return
    val k = textColors()
    val c = LocalPocketColors.current
    val s = TextSheetSize
    val landscape = maxWidth > maxHeight
    val frame = if (landscape) {
        val safeEnd = WindowInsets.safeDrawing.asPaddingValues().calculateEndPadding(LocalLayoutDirection.current)
        val f = landscapeCard(maxWidth, maxHeight, safeEnd, footButtons(), PocketSize.ReferenceWidth - s.Inset * 2, if (t.styleTall) null else s.HalfTall)
        TextSheetFrame(f.x, f.y, f.width, f.height)
    } else {
        textSheetFrame(maxWidth, maxHeight, footButtons(), t.styleTall, WindowInsets.statusBars.asPaddingValues().calculateTopPadding())
    }
    val importFont = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris -> if (uris.isNotEmpty()) t.importFonts(uris) }
    val shape = SmoothCornerShape(PocketSize.SheetCorner)
    Box(
        Modifier.offset(frame.x, frame.top).size(frame.width, frame.height).shadow(12.dp, shape).clip(shape).background(k.sheet)
            .pointerInput(Unit) { detectTapGestures { } },
    ) {
        // the grabber: up a step, down back to the keyboard
        var dragged = 0f
        Box(
            Modifier.fillMaxWidth().height(25.dp).pointerInput(Unit) {
                detectVerticalDragGestures(
                    onDragStart = { dragged = 0f },
                    onDragEnd = {
                        when {
                            dragged < -24f -> t.styleTall = true
                            dragged > 24f && t.styleTall -> t.styleTall = false
                            dragged > 24f -> t.showKeyboard()
                        }
                    },
                ) { _, dy -> dragged += dy }
            },
            contentAlignment = Alignment.TopCenter,
        ) {
            Box(Modifier.padding(top = s.GrabberTop).size(PocketSize.GrabberWidth, 5.dp).clip(CircleShape).background(c.grabber))
        }
        val xs = textSheetButtons(frame.width)
        SheetDisc(PcIcons.Cross, tr("Cancel"), xs[0], s.CancelGlyph, k.button, k.glyph) { t.cancelStyle() }
        SheetDisc(PcIcons.Keyboard, tr("Show Keyboard"), xs[1], s.KeyboardGlyph, k.button, k.glyph) { t.showKeyboard() }
        SheetDisc(PcIcons.TabImport, tr("Import"), xs[2], s.ImportGlyph, k.button, k.glyph) {
            runCatching { importFont.launch(arrayOf("font/ttf", "font/otf", "font/sfnt", "font/collection", "application/font-sfnt", "application/x-font-ttf", "application/x-font-otf", "application/octet-stream")) }
        }
        SheetDisc(PcIcons.DoneTick, tr("Done"), xs[3], s.DoneGlyph, if (c.light) TextDone else c.accent, Color.White) { t.end(true) }
        // Typeface | Design | Attributes
        Row(
            Modifier.offset(s.Margin, s.SegmentTop).size(frame.width - s.Margin * 2, s.SegmentTall).clip(CircleShape).background(k.segmentTrack).padding(2.dp),
        ) {
            listOf(tr("Typeface"), tr("Design"), tr("Attributes")).forEachIndexed { i, name ->
                Box(
                    Modifier.weight(1f).fillMaxHeight().clip(CircleShape).background(if (i == t.styleTab) c.accent else Color.Transparent).clickable { t.styleTab = i },
                    contentAlignment = Alignment.Center,
                ) {
                    Text(name, color = if (i == t.styleTab) Color.White else k.segmentInk, fontSize = 13.sp, maxLines = 1)
                }
            }
        }
        val room = frame.height - s.ContentTop
        Box(Modifier.offset(s.Margin, s.ContentTop).width(frame.width - s.Margin * 2).height(room)) {
            when (t.styleTab) {
                0 -> TypefaceTab(t, frame.width, k, c.accent)
                1 -> DesignTab(t, info, k, c.accent, room)
                else -> AttributesTab(t, info, frame.width, k, c.accent)
            }
        }
    }
}

@Composable
private fun SheetDisc(icon: ImageVector, name: String, x: Dp, glyph: Dp, fill: Color, tint: Color, onClick: () -> Unit) {
    Box(
        Modifier.offset(x, TextSheetSize.ButtonTop).size(TextSheetSize.Button).clip(CircleShape).background(fill).clickable(onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Icon(icon, name, Modifier.requiredSize(glyph), tint = tint)
    }
}

/** The typefaces at the left, each in its own face (the chosen one a blue pill), their styles at the right. */
@Composable
private fun TypefaceTab(t: PocketTextEdit, sheetWidth: Dp, k: TextColors, accent: Color) {
    val s = TextSheetSize
    val (familiesWide, stylesWide) = typefaceListWidths(sheetWidth)
    val look = t.look
    val font = look?.font ?: t.info?.font.orEmpty()
    val faces = remember { io.github.artcraftandroid.procraft.core.textStyleFaces() }
    val regular = remember(faces) { (faces.filter { !it.italic }.ifEmpty { faces }).minByOrNull { kotlin.math.abs(it.weight.toInt() - 400) } }
    Row(Modifier.fillMaxSize().clip(SmoothCornerShape(topStart = 12.dp, topEnd = 12.dp))) {
        LazyColumn(Modifier.width(familiesWide).fillMaxHeight().background(k.list), contentPadding = androidx.compose.foundation.layout.PaddingValues(top = s.ListTop)) {
            items(t.families) { f ->
                val on = f.family == font
                Box(Modifier.fillMaxWidth().height(s.ListRow).clickable { t.restyle(TextStyleChange.Font(f.family)) }, contentAlignment = Alignment.CenterStart) {
                    if (on) Box(Modifier.width(familiesWide - 7.dp).height(s.ListPill).clip(CircleShape).background(accent))
                    ListName(f.name, f.family, regular?.weight?.toInt() ?: 400, false, if (on) Color.White else k.ink)
                }
            }
        }
        Box(Modifier.width(1.dp).fillMaxHeight().background(k.track))
        LazyColumn(Modifier.width(stylesWide - 1.dp).fillMaxHeight().background(k.styleList), contentPadding = androidx.compose.foundation.layout.PaddingValues(top = s.ListTop)) {
            items(faces) { f ->
                Box(Modifier.fillMaxWidth().height(s.ListRow).clickable { t.restyle(TextStyleChange.Style(f.name)) }, contentAlignment = Alignment.CenterStart) {
                    ListName(f.name, font, f.weight.toInt(), f.italic, k.ink)
                }
            }
        }
    }
}

@Composable
private fun ListName(name: String, family: String, weight: Int, italic: Boolean, ink: Color) {
    val face = remember(family, weight, italic) { FontFamily(listTypeface(family, weight, italic)) }
    Text(name, Modifier.padding(start = TextSheetSize.ListTextX, end = 6.dp), color = ink, fontSize = 14.sp, fontFamily = face, maxLines = 1)
}

/** [family] in [weight] (slanted if [italic]) as Android draws it, for the lists (the canvas's text is the core's). */
fun listTypeface(family: String, weight: Int, italic: Boolean): android.graphics.Typeface {
    val base = if (family.startsWith("file:")) {
        val path = family.removePrefix("file:")
        val start = path.substringAfterLast('#', "").toIntOrNull()
        runCatching {
            if (start != null) android.graphics.Typeface.Builder(path.substringBeforeLast('#')).setTtcIndex(start).build()
            else android.graphics.Typeface.createFromFile(path)
        }.getOrNull() ?: android.graphics.Typeface.SANS_SERIF
    } else {
        android.graphics.Typeface.create(family.ifEmpty { "sans-serif" }, android.graphics.Typeface.NORMAL)
    }
    if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.P) return android.graphics.Typeface.create(base, weight.coerceIn(1, 1000), italic)
    val bold = weight >= 600
    return android.graphics.Typeface.create(base, if (bold && italic) android.graphics.Typeface.BOLD_ITALIC else if (bold) android.graphics.Typeface.BOLD else if (italic) android.graphics.Typeface.ITALIC else android.graphics.Typeface.NORMAL)
}

/** Size, Kerning, Tracking, Leading, Baseline and Opacity, each a row with its value and a thin bar. */
@Composable
private fun DesignTab(t: PocketTextEdit, info: TextInfo, k: TextColors, accent: Color, room: Dp) {
    val s = TextSheetSize
    val r = TextRanges
    val dpi = t.dpi()
    val pt = { px: Float -> px * 72f / dpi }
    val look = t.look
    val size = look?.size ?: info.size
    val kerning = look?.kerning ?: info.kerning
    val tracking = look?.tracking ?: info.tracking
    val baseline = look?.baseline ?: info.baseline
    val opacity = look?.opacity ?: info.opacity
    val tall = s.DesignCardTall
    Box(
        Modifier.fillMaxWidth().height(tall).clip(SmoothCornerShape(12.dp)).background(androidx.compose.ui.graphics.Brush.verticalGradient(listOf(k.cardTop, k.card)))
            .verticalScroll(rememberScrollState()),
    ) {
        Column(Modifier.padding(top = s.DesignFirstRow)) {
            DesignRow(tr("Size"), r.sizePlace(size, dpi), pointsText(pt(size)), false, k, accent) { t.restyle(TextStyleChange.Size(r.sizeAt(it, dpi))) }
            DesignRow(tr("Kerning"), r.bothPlace(kerning, r.SPACING_MOST), percentOne(kerning), true, k, accent) { t.restyle(TextStyleChange.Kerning(r.bothAt(it, r.SPACING_MOST))) }
            DesignRow(tr("Tracking"), r.bothPlace(tracking, r.SPACING_MOST), percentOne(tracking), true, k, accent) { t.restyle(TextStyleChange.Tracking(r.bothAt(it, r.SPACING_MOST))) }
            // Leading and Baseline in pixels on their bars (the core keeps them in sizes)
            val offsetMost = r.offsetMost(dpi)
            val leadingPx = info.leading * info.size
            DesignRow(tr("Leading"), r.bothPlace(leadingPx, offsetMost), wholePointsText(pt(leadingPx)), true, k, accent) { v ->
                t.change { it.copy(leading = r.offsetInSizes(r.bothAt(v, offsetMost), it.size)) }
            }
            DesignRow(tr("Baseline"), r.bothPlace(baseline * size, offsetMost), wholePointsText(pt(baseline * size)), true, k, accent) {
                t.restyle(TextStyleChange.Baseline(r.offsetInSizes(r.bothAt(it, offsetMost), size)))
            }
            DesignRow(tr("Opacity"), opacity.coerceIn(0f, 1f), percentOne(opacity), false, k, accent) { t.restyle(TextStyleChange.Opacity(it)) }
        }
    }
}

/** A Design row: its name and value over a 3-pt bar, blue from the left (or from its middle, for a two-way one) to a white thumb. */
@Composable
private fun DesignRow(name: String, place: Float, shown: String, both: Boolean, k: TextColors, accent: Color, onChange: (Float) -> Unit) {
    val s = TextSheetSize
    val change by rememberUpdatedState(onChange)
    var held by remember { mutableStateOf(false) }
    val grow by animateFloatAsState(if (held) 1f else 0f, label = "thumb")
    Box(
        Modifier.fillMaxWidth().height(s.DesignPitch).pointerInput(Unit) {
            fun at(x: Float): Float {
                val from = (s.DesignTrackX + s.DesignThumbInset).toPx()
                val to = size.width - (s.DesignTrackRight + s.DesignThumbInset).toPx()
                return ((x - from) / (to - from).coerceAtLeast(1f)).coerceIn(0f, 1f)
            }
            awaitEachGesture {
                val down = awaitFirstDown()
                down.consume()
                held = true
                change(at(down.position.x))
                try {
                    while (true) {
                        val ch = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: break
                        if (!ch.pressed) break
                        change(at(ch.position.x))
                        ch.consume()
                    }
                } finally {
                    held = false
                }
            }
        }.drawBehind {
            val y = s.DesignTrackY.toPx()
            val h = 3.dp.toPx()
            val left = s.DesignTrackX.toPx()
            val right = size.width - s.DesignTrackRight.toPx()
            val from = left + s.DesignThumbInset.toPx()
            val to = right - s.DesignThumbInset.toPx()
            val x = from + (to - from) * place.coerceIn(0f, 1f)
            drawRoundRect(k.track, Offset(left, y - h / 2f), Size(right - left, h), CornerRadius(h / 2f))
            if (both) {
                val mid = (from + to) / 2f
                drawRoundRect(accent, Offset(minOf(mid, x), y - h / 2f), Size(kotlin.math.abs(x - mid), h), CornerRadius(h / 2f))
                drawLine(k.track, Offset(mid, y - 5.dp.toPx()), Offset(mid, y + 5.dp.toPx()), 1.dp.toPx())
            } else {
                drawRoundRect(accent, Offset(left, y - h / 2f), Size(x - left, h), CornerRadius(h / 2f))
            }
            // held, the thumb grows into the dragged capsule and its soft shadow takes the small one's place
            val (tw, th) = designThumbSize(grow).let { (w, t) -> w.toPx() to t.toPx() }
            if (grow < 1f) {
                drawRoundRect(Color(0x33000000).copy(alpha = 0.2f * (1f - grow)), Offset(x - tw / 2f, y - th / 2f + 0.5.dp.toPx()), Size(tw, th), CornerRadius(th / 2f))
            }
            if (grow > 0f) {
                val fall = s.DragShadowFall.toPx()
                val drop = s.DragShadowDrop.toPx()
                val alphas = shadowLayers(s.DRAG_SHADOW * grow, s.DRAG_SHADOW_LAYERS)
                val thumb = Path().apply { addRoundRect(RoundRect(x - tw / 2f, y - th / 2f, x + tw / 2f, y + th / 2f, CornerRadius(th / 2f))) }
                clipPath(thumb, ClipOp.Difference) {
                    alphas.forEachIndexed { i, a ->
                        val e = fall * (i + 1) / alphas.size
                        drawRoundRect(Color.Black.copy(alpha = a), Offset(x - tw / 2f - e, y - th / 2f - e + drop), Size(tw + 2 * e, th + 2 * e), CornerRadius(th / 2f + e))
                    }
                }
            }
            drawRoundRect(Color.White, Offset(x - tw / 2f, y - th / 2f), Size(tw, th), CornerRadius(th / 2f))
        },
    ) {
        Text(name, Modifier.padding(start = s.DesignLabelX, top = 5.dp), color = k.ink, fontSize = 17.sp, maxLines = 1)
        Text(shown, Modifier.align(Alignment.TopEnd).padding(end = s.DesignValueRight, top = 7.dp), color = k.ink, fontSize = 15.sp, maxLines = 1)
    }
}

/** The alignments in one capsule, then Underline, Text Outline and vertical text, then Uppercase's switch. */
@Composable
private fun AttributesTab(t: PocketTextEdit, info: TextInfo, sheetWidth: Dp, k: TextColors, accent: Color) {
    val s = TextSheetSize
    val look = t.look
    val underline = look?.underline ?: info.underline
    val outline = look?.outline ?: info.outline
    val aligns = listOf(
        TextAlignment.LEFT to PcIcons.AlignLeft, TextAlignment.CENTER to PcIcons.AlignCenter,
        TextAlignment.RIGHT to PcIcons.AlignRight, TextAlignment.JUSTIFY to PcIcons.AlignJustify,
    )
    val names = listOf(tr("Align Left"), tr("Align Center"), tr("Align Right"), tr("Justify"))
    val toggle = textToggleWidth(sheetWidth)
    Box(Modifier.fillMaxWidth().height(s.AttrCardTall).clip(SmoothCornerShape(12.dp)).background(androidx.compose.ui.graphics.Brush.verticalGradient(listOf(k.cardTop, k.card)))) {
        Row(Modifier.offset(s.AttrInset, s.AlignTop).fillMaxWidth().padding(end = s.AttrInset * 2).height(s.AlignTall).clip(CircleShape).background(k.alignTrack).padding(2.dp)) {
            aligns.forEachIndexed { i, (a, icon) ->
                val on = info.align == a
                Box(Modifier.weight(1f).fillMaxHeight().clip(CircleShape).background(if (on) accent else Color.Transparent).clickable { t.change { it.copy(align = a) } }, contentAlignment = Alignment.Center) {
                    Icon(icon, names[i], Modifier.requiredSize(s.AlignGlyph), tint = if (on) Color.White else k.ink)
                }
            }
        }
        Row(Modifier.offset(s.AttrInset, s.ToggleTop), horizontalArrangement = Arrangement.spacedBy(s.ToggleGap)) {
            AttrToggle(PcIcons.TextUnderline, tr("Underline"), underline, toggle, s.UnderlineGlyph, k, accent) { t.restyle(TextStyleChange.Underline(!underline)) }
            AttrToggle(PcIcons.TextOutline, tr("Text Outline"), outline, toggle, s.OutlineGlyph, k, accent) { t.restyle(TextStyleChange.Outline(!outline)) }
            AttrToggle(PcIcons.TextVertical, tr("Vertical"), info.vertical, toggle, s.VerticalGlyph, k, accent) { t.change { it.copy(vertical = !it.vertical) } }
        }
        Row(
            Modifier.offset(y = s.UppercaseMiddle - 18.dp).fillMaxWidth().height(36.dp).padding(start = s.UppercaseX, end = s.UppercaseX),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(tr("Uppercase"), Modifier.weight(1f), color = k.ink, fontSize = 17.sp, maxLines = 1)
            PocketSwitch(info.allCaps) { on -> t.change { it.copy(allCaps = on) } }
        }
    }
}

@Composable
private fun AttrToggle(icon: ImageVector, name: String, on: Boolean, width: Dp, glyph: Dp, k: TextColors, accent: Color, onClick: () -> Unit) {
    Box(
        Modifier.size(width, TextSheetSize.ToggleTall).clip(CircleShape).background(if (on) accent else k.toggleOff).clickable(onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Icon(icon, name, Modifier.requiredSize(glyph), tint = if (on) Color.White else k.ink)
    }
}
