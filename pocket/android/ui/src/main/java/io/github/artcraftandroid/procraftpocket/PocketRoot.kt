package io.github.artcraftandroid.procraftpocket

import androidx.compose.runtime.Composable
import androidx.lifecycle.viewmodel.compose.viewModel

/** Pocket's interface, whole: what a hosting activity shows, dark unless the light interface is on. */
@Composable
fun PocketRoot(vm: PocketViewModel = viewModel()) {
    PocketTheme(light = vm.lightInterface) {
        when (vm.screen) {
            PocketScreen.Gallery -> PocketGallery(vm)
            is PocketScreen.Canvas -> PocketCanvas(vm)
        }
    }
}
