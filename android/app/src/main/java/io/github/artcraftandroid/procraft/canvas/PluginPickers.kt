package io.github.artcraftandroid.procraft.canvas

import android.net.Uri
import androidx.activity.ComponentActivity
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts.CreateDocument
import androidx.activity.result.contract.ActivityResultContracts.OpenDocument
import androidx.activity.result.contract.ActivityResultContracts.OpenMultipleDocuments
import androidx.activity.result.contract.ActivityResultContracts.PickMultipleVisualMedia
import androidx.activity.result.contract.ActivityResultContracts.PickVisualMedia
import io.github.artcraftandroid.procraft.AppLog
import io.github.artcraftandroid.procraft.core.PluginPickFrom

/**
 * The system's pickers plugins' files come and go through ([PluginFilePicks]), registered with [activity]
 * as it is made: its document picker, its photo picker and its own way to save a file. What they give goes
 * to [picked].
 */
class PluginPickers(activity: ComponentActivity, private val picked: (List<Uri>) -> Unit) {
    private val one = activity.registerForActivityResult(OpenDocument()) { picked(listOfNotNull(it)) }
    private val many = activity.registerForActivityResult(OpenMultipleDocuments()) { picked(it) }
    private val photo = activity.registerForActivityResult(PickVisualMedia()) { picked(listOfNotNull(it)) }
    private val photos = activity.registerForActivityResult(PickMultipleVisualMedia()) { picked(it) }
    private val save = activity.registerForActivityResult(CreateDocument("application/octet-stream")) { picked(listOfNotNull(it)) }

    /** The picker for [ask] shown, true if it opened. */
    fun open(ask: PluginFileAsk): Boolean = runCatching {
        when (ask) {
            is PluginFileAsk.Save -> save.launch(ask.name)
            is PluginFileAsk.Pick -> {
                val images = PickVisualMediaRequest(PickVisualMedia.ImageOnly)
                val types = PluginFilePicks.types(ask.pick.accept)
                when {
                    ask.pick.from == PluginPickFrom.PHOTOS && ask.pick.many -> photos.launch(images)
                    ask.pick.from == PluginPickFrom.PHOTOS -> photo.launch(images)
                    ask.pick.many -> many.launch(types)
                    else -> one.launch(types)
                }
            }
        }
    }.onFailure { AppLog.e("ProCraft", "opening a picker for a plugin", it) }.isSuccess
}
