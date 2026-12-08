package io.github.artcraftandroid.procraftpocket

import androidx.compose.runtime.Composable

/** The panel open over the canvas. */
@Composable
fun PocketPanel(vm: PocketViewModel, panel: Panel) {
    val session = vm.session ?: return
    when (panel) {
        Panel.Brushes -> BrushLibrarySheet(vm, session) // screen:brushes
        Panel.Studio -> BrushStudio(vm, session) // screen:brushes
        Panel.Colours -> ColoursSheet(vm, session) // screen:colours
        Panel.Layers -> LayersSheet(vm, session) // screen:colours
        Panel.Adjustments -> AdjustmentsSheet(vm, session) // screen:tools
        Panel.Selection -> SelectionSheet(vm, session) // screen:tools
        Panel.Transform -> TransformSheet(vm, session) // screen:tools
        Panel.Actions -> ActionsSheet(vm, session) // screen:tools
        else -> Unit
    }
}
