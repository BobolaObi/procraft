package io.github.artcraftandroid.procraftpocket

import android.graphics.BitmapFactory
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.produceState
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.viewmodel.compose.viewModel
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

// The screens are placeholders that only make the app work end to end: the phone layout (sizes,
// colours, bars, sheets) comes from the reference captures, screen by screen.

/** Pocket's interface, whole: what a hosting activity shows. */
@Composable
fun PocketRoot(vm: PocketViewModel = viewModel()) {
    MaterialTheme {
        when (vm.screen) {
            PocketScreen.Gallery -> PocketGallery(vm)
            is PocketScreen.Canvas -> PocketCanvas(vm)
        }
    }
}

@Composable
private fun PocketGallery(vm: PocketViewModel) {
    val metrics = LocalContext.current.resources.displayMetrics
    Column(Modifier.fillMaxSize().safeDrawingPadding()) {
        Row(Modifier.fillMaxWidth().padding(8.dp)) {
            Text(stringResource(R.string.pocket_gallery), Modifier.weight(1f).padding(8.dp), style = MaterialTheme.typography.titleLarge)
            TextButton(onClick = { vm.newCanvas(metrics.widthPixels, metrics.heightPixels) }, enabled = !vm.busy) {
                Text(stringResource(R.string.pocket_new_canvas))
            }
        }
        LazyVerticalGrid(GridCells.Fixed(2), Modifier.fillMaxSize().padding(8.dp)) {
            items(vm.items, key = { it.dir }) { item ->
                Column(Modifier.padding(8.dp).clickable(enabled = !vm.busy) { vm.open(item) }) {
                    Thumbnail(item)
                    Text(item.name, Modifier.padding(top = 4.dp), maxLines = 1, style = MaterialTheme.typography.bodyMedium)
                }
            }
        }
    }
}

@Composable
private fun Thumbnail(item: GalleryItem) {
    val picture by produceState<ImageBitmap?>(null, item.dir, item.modifiedMs) {
        value = withContext(Dispatchers.IO) { BitmapFactory.decodeFile(item.thumbnail.path)?.asImageBitmap() }
    }
    val ratio = if (item.width > 0 && item.height > 0) item.width.toFloat() / item.height else 0.75f
    Box(Modifier.fillMaxWidth().aspectRatio(ratio).background(Color.LightGray)) {
        picture?.let { Image(it, item.name, Modifier.fillMaxSize(), contentScale = ContentScale.Fit) }
    }
}

@Composable
private fun PocketCanvas(vm: PocketViewModel) {
    BackHandler { vm.back() }
    val session = vm.session ?: return
    Box(Modifier.fillMaxSize()) {
        key(session) {
            AndroidView(
                factory = { PocketCanvasView(it, session) },
                modifier = Modifier.fillMaxSize(),
                onRelease = {
                    it.finish()
                    vm.canvasReleased()
                },
            )
        }
        TextButton(onClick = { vm.back() }, modifier = Modifier.safeDrawingPadding().padding(8.dp)) {
            Text(stringResource(R.string.pocket_gallery))
        }
    }
}
