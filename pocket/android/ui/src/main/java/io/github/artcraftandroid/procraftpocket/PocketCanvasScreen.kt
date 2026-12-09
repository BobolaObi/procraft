package io.github.artcraftandroid.procraftpocket

import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.calculateStartPadding
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import io.github.artcraftandroid.procraft.core.ToolKind
import io.github.artcraftandroid.procraft.ui.PcIcons

/** The canvas: the artwork under the tool cluster, the side bar, the message bar and the open panel. */
@Composable
fun PocketCanvas(vm: PocketViewModel) {
    BackHandler { vm.back() }
    val session = vm.session ?: return
    val c = LocalPocketColors.current
    BoxWithConstraints(Modifier.fillMaxSize().background(c.gallery)) {
        key(session) {
            AndroidView(
                factory = { ctx ->
                    PocketCanvasView(ctx, session).also { v ->
                        v.onStep = { name, verb -> vm.step(name, verb) }
                        v.onChanged = { vm.changed() }
                        v.onCopyPaste = { vm.copyPasteOpen = true }
                        v.onPick = { x, y -> vm.pickAt(x, y) }
                        v.onPickEnd = { taken -> if (taken) vm.finishPick() else vm.cancelPick() }
                        v.onTouched = { vm.followTouch() }
                        v.onViewMoved = { vm.refreshView() }
                        v.onViewSettles = { vm.followView() }
                        v.onGuide = { vm.guideTouched() }
                        v.onTransformMoved = { vm.showTransform(it) }
                        v.onTransformHeld = { handle, x, y -> vm.holdTransform(handle, x, y) }
                        v.onTransformLetGo = { handle, x, y -> vm.letGoTransform(handle, x, y) }
                        v.transforming = { vm.transformBox != null }
                    }
                },
                modifier = Modifier.fillMaxSize(),
                onRelease = {
                    it.finish()
                    vm.canvasReleased()
                },
            )
        }
        GuideOverlay(vm)
        TransformOverlay(vm)
        val landscape = maxWidth > maxHeight
        val insets = WindowInsets.safeDrawing.asPaddingValues()
        val dir = LocalLayoutDirection.current
        val safeTop = insets.calculateTopPadding()
        val safeStart = insets.calculateStartPadding(dir)
        val panel = vm.panel
        val cropping = vm.crop != null
        val (clusterX, clusterY) = clusterOrigin(landscape, safeStart, safeTop)
        val showCluster = panel != Panel.Studio && !cropping && !vm.guideEditing && !vm.replaying
        val sliders = if (panel != Panel.Colours && showCluster) sideSliderSpots(maxWidth, maxHeight, landscape, safeStart, vm.rightHanded, vm.pressureSlider) else emptyList()
        // what Auto-hide Interface steps aside, in window pixels
        val density = LocalDensity.current.density
        val edges = barEdges(if (showCluster) clusterX to clusterY else null, vm.clusterExpanded, sliders).map { it.scaled(density) }
        SideEffect { vm.barEdges = edges }
        val shown by animateFloatAsState(if (vm.barsHidden) 0f else 1f, tween(BARS_FADE_MS), label = "bars")
        if (shown > 0f) {
            Box(Modifier.fillMaxSize().graphicsLayer { alpha = shown }) {
                SideBar(vm, sliders)
                if (showCluster) ToolCluster(vm, Modifier.offset(clusterX, clusterY))
            }
        }
        if (showCluster) {
            MessageBar(vm.message, Modifier.fillMaxWidth().offset(y = clusterY + if (vm.clusterExpanded) PocketSize.MessageTopExpanded else PocketSize.MessageTopCollapsed))
        }
        if (!cropping && !vm.guideEditing) AssistBar(vm)
        if (!cropping && !vm.guideEditing) ReferenceWindow(vm)
        if (cropping) CropOverlay(vm)
        GuideEditor(vm)
        if (panel != null) PocketPanel(vm, panel)
        if (panel == Panel.Actions && vm.delaysOpen) DelaysSheet(vm)
        if (panel == Panel.Actions && vm.brushScalingOpen) BrushScalingMenu(vm)
        vm.picking?.let { EyedropperRing(it, vm) }
        if (vm.copyPasteOpen) CopyPastePanel(vm)
        if (vm.canvasInfoOpen) CanvasInfoPage(vm, session)
        if (vm.replaying) TimeLapseReplay(vm)
        // a menu and the alert asking before something goes, over everything
        vm.menu?.let { MenuLayer(it) { vm.menu = null } }
        vm.alert?.let { AlertLayer(it) { vm.alert = null } }
    }
}

/** How long the cluster and the side bar take to step aside and come back. */
private const val BARS_FADE_MS = 200

/**
 * The tool cluster: Paint and More, or (expanded) the tools, Layers and the colour over the panels.
 * More expands it; a swipe down on it expands it too, a swipe up collapses it.
 */
@Composable
fun ToolCluster(vm: PocketViewModel, modifier: Modifier = Modifier) {
    val c = LocalPocketColors.current
    val rev = vm.revision
    val expanded = vm.clusterExpanded
    val (w, h) = clusterSize(expanded)
    val shape = RoundedCornerShape(PocketSize.ClusterRowHeight / 2)
    val tool = remember(rev) { vm.tool() }
    Box(
        modifier.size(w, h).clip(shape).background(c.capsule).border(PocketSize.ClusterEdge, c.capsuleEdge, shape)
            .pointerInput(Unit) {
                var dragged = 0f
                detectVerticalDragGestures(
                    onDragStart = { dragged = 0f },
                    onDragEnd = { clusterSwipe(dragged / density)?.let { vm.clusterExpanded = it } },
                ) { _, dy -> dragged += dy }
            },
    ) {
        for (slot in clusterSlots(expanded)) {
            Box(Modifier.offset(slot.x, slot.y).size(slot.size).clickable { tap(vm, slot.button) }, contentAlignment = Alignment.Center) {
                ClusterGlyph(vm, slot.button, tool, rev, c)
            }
        }
    }
}

/** What a vertical swipe of [points] on the cluster does: down expands it, up collapses it; a short one, nothing. */
fun clusterSwipe(points: Float): Boolean? = when {
    points >= SWIPE_POINTS -> true
    points <= -SWIPE_POINTS -> false
    else -> null
}

private const val SWIPE_POINTS = 12f

private fun tap(vm: PocketViewModel, b: ClusterButton) {
    when (b) {
        ClusterButton.Paint -> vm.tapTool(if (vm.clusterExpanded) ToolKind.PAINT else vm.tool())
        ClusterButton.Smudge -> vm.tapTool(ToolKind.SMUDGE)
        ClusterButton.Erase -> vm.tapTool(ToolKind.ERASE)
        ClusterButton.Layers -> vm.toggle(Panel.Layers)
        ClusterButton.Colour -> vm.toggle(Panel.Colours)
        ClusterButton.Gallery -> {
            vm.open(null)
            vm.back()
        }
        ClusterButton.Actions -> vm.toggle(Panel.Actions)
        ClusterButton.Adjustments -> vm.toggle(Panel.Adjustments)
        ClusterButton.Selection -> vm.toggle(Panel.Selection)
        ClusterButton.Transform -> vm.toggle(Panel.Transform)
        ClusterButton.More -> vm.clusterExpanded = true
    }
}

/** Which panel a cluster button opens, if it opens one. */
fun panelOf(b: ClusterButton): Panel? = when (b) {
    ClusterButton.Layers -> Panel.Layers
    ClusterButton.Colour -> Panel.Colours
    ClusterButton.Actions -> Panel.Actions
    ClusterButton.Adjustments -> Panel.Adjustments
    ClusterButton.Selection -> Panel.Selection
    ClusterButton.Transform -> Panel.Transform
    else -> null
}

/** A tool's button is lit while it is the tool; a panel's while it is open (the brush panels light their tool). */
fun lit(b: ClusterButton, tool: ToolKind, panel: Panel?, expanded: Boolean): Boolean = when (b) {
    ClusterButton.Paint -> if (expanded) tool == ToolKind.PAINT else true
    ClusterButton.Smudge -> tool == ToolKind.SMUDGE
    ClusterButton.Erase -> tool == ToolKind.ERASE
    else -> panel != null && panelOf(b) == panel
}

@Composable
private fun ClusterGlyph(vm: PocketViewModel, b: ClusterButton, tool: ToolKind, rev: Int, c: PocketColors) {
    when (b) {
        ClusterButton.Colour -> {
            val rgb = remember(rev) { vm.session?.color() ?: listOf(0f, 0.467f, 1f) }
            Box(Modifier.size(PocketSize.ColourRing).border(PocketSize.ColourRingWidth, c.glyphDim, CircleShape), contentAlignment = Alignment.Center) {
                Box(Modifier.size(PocketSize.ColourWell).clip(CircleShape).background(Color(rgb[0], rgb[1], rgb[2])))
            }
        }
        ClusterButton.More -> Row(horizontalArrangement = Arrangement.spacedBy(PocketSize.MoreDotPitch - PocketSize.MoreDot)) {
            repeat(3) { Box(Modifier.size(PocketSize.MoreDot).clip(CircleShape).background(c.glyphDim)) }
        }
        else -> {
            val on = lit(b, tool, vm.panel, vm.clusterExpanded)
            val icon = glyphOf(if (b == ClusterButton.Paint && !vm.clusterExpanded) toolButton(tool) else b)
            val firstRow = b.ordinal <= ClusterButton.Colour.ordinal
            if (on) Box(Modifier.size(PocketSize.ActiveDisc).clip(CircleShape).background(c.accent))
            Icon(icon, b.name, Modifier.size(PocketSize.GlyphSize), tint = if (on) c.onAccent else if (firstRow) c.glyph else c.glyphDim)
        }
    }
}

/** The tool's own button. */
fun toolButton(t: ToolKind): ClusterButton = when (t) {
    ToolKind.PAINT -> ClusterButton.Paint
    ToolKind.SMUDGE -> ClusterButton.Smudge
    ToolKind.ERASE -> ClusterButton.Erase
}

private fun glyphOf(b: ClusterButton): ImageVector = when (b) {
    ClusterButton.Paint -> PcIcons.Brush
    ClusterButton.Smudge -> PcIcons.Smudge
    ClusterButton.Erase -> PcIcons.Erase
    ClusterButton.Layers -> PcIcons.Layers
    ClusterButton.Gallery -> PcIcons.ChevronLeft
    ClusterButton.Actions -> PcIcons.Actions
    ClusterButton.Adjustments -> PcIcons.Adjustments
    ClusterButton.Selection -> PcIcons.Selection
    ClusterButton.Transform -> PcIcons.Transform
    ClusterButton.Colour, ClusterButton.More -> PcIcons.More
}

/** The side bar at [spots] ([sideSliderSpots]): the brush's size over its second slider. */
@Composable
private fun SideBar(vm: PocketViewModel, spots: List<Pair<Dp, Dp>>) {
    if (spots.isEmpty()) return
    val (size, opacity) = remember(vm.revision) { vm.sliders() }
    SideSlider(size, Modifier.offset(spots[0].first, spots[0].second), "Brush Size Slider") { vm.setSize(it) }
    spots.getOrNull(1)?.let { (x, y) -> SideSlider(opacity, Modifier.offset(x, y), "Brush Pressure Slider") { vm.setOpacity(it) } }
}

/** One of the side bar's upright sliders: a capsule with a round thumb, the top its most. */
@Composable
private fun SideSlider(value: Float, modifier: Modifier, name: String, onChange: (Float) -> Unit) {
    val c = LocalPocketColors.current
    val pad = (PocketSize.SliderWidth - PocketSize.SliderThumb) / 2
    val travel = PocketSize.SliderHeight - PocketSize.SliderThumb - pad * 2
    Box(
        modifier.size(PocketSize.SliderWidth, PocketSize.SliderHeight).shadow(3.dp, CircleShape).clip(CircleShape).background(c.sliderTrack)
            .pointerInput(name) {
                val span = (size.height - (pad * 2 + PocketSize.SliderThumb).toPx()).coerceAtLeast(1f)
                detectVerticalDragGestures { ch, _ -> onChange(1f - ((ch.position.y - (pad + PocketSize.SliderThumb / 2).toPx()) / span).coerceIn(0f, 1f)) }
            },
    ) {
        Box(Modifier.offset(pad, pad + travel * (1f - value.coerceIn(0f, 1f))).size(PocketSize.SliderThumb).shadow(2.dp, CircleShape).clip(CircleShape).background(c.sliderThumb))
    }
}

/** The message bar: what was undone or redone, a bold verb then its name, in a capsule centred at the top. */
@Composable
private fun MessageBar(message: Pair<String, String>?, modifier: Modifier) {
    val c = LocalPocketColors.current
    val m = message ?: return
    Box(modifier, contentAlignment = Alignment.TopCenter) {
        Box(Modifier.height(PocketSize.MessageHeight).clip(CircleShape).background(c.message).padding(horizontal = 18.dp), contentAlignment = Alignment.Center) {
            Text(
                buildAnnotatedString {
                    withStyle(SpanStyle(fontWeight = FontWeight.Bold)) { append(m.first) }
                    append("  ")
                    append(m.second)
                },
                color = c.messageText, fontSize = 15.sp,
            )
        }
    }
}
