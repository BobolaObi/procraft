package io.github.artcraftandroid.procraftpocket

import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.lifecycle.viewmodel.compose.viewModel

/**
 * Pocket's interface, whole: what a hosting activity shows, dark unless the light interface is on.
 * Its screens learn how much wider than the measured phone this one is ([LocalWidthExtra]).
 */
@Composable
fun PocketRoot(vm: PocketViewModel = viewModel()) {
    PocketTheme(light = vm.lightInterface) {
        BoxWithConstraints(Modifier.fillMaxSize()) {
            CompositionLocalProvider(LocalWidthExtra provides widthExtra(maxWidth, maxWidth > maxHeight)) {
                when (vm.screen) {
                    PocketScreen.Gallery -> PocketGallery(vm)
                    is PocketScreen.Canvas -> PocketCanvas(vm)
                }
            }
        }
    }
}
