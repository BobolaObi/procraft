package io.github.artcraftandroid.procraft

import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.lifecycle.viewModelScope
import io.github.artcraftandroid.procraft.core.InterfaceChoice
import io.github.artcraftandroid.procraft.ui.LOG_NOT_READY
import io.github.artcraftandroid.procraft.ui.shareLog
import io.github.artcraftandroid.procraftpocket.PocketRoot
import io.github.artcraftandroid.procraftpocket.PocketViewModel

/**
 * The phone interface, Pocket, when it is the one chosen: [MainActivity] (the launcher's and the
 * files' way into the app) starts it, as a switch from the full interface does. Prefs' Pocket / Full
 * switches back, the open artwork taken along.
 */
class PocketActivity : ComponentActivity() {
    private val vm: PocketViewModel by viewModels()

    // a folder or files a plugin asked for (files.pick_folder, files.pick, files.save): the system's pickers, their answers back to the model
    private val pluginFolderPicker = registerForActivityResult(androidx.activity.result.contract.ActivityResultContracts.OpenDocumentTree()) { tree ->
        vm.pluginFolderPicked(tree)
    }
    private val pluginFolderOpener: () -> Boolean = {
        runCatching { pluginFolderPicker.launch(null) }.onFailure { AppLog.e("ProCraft", "opening the folder picker for a plugin", it) }.isSuccess
    }
    private val pluginPickers = io.github.artcraftandroid.procraft.canvas.PluginPickers(this) { vm.pluginFiles.picked(it) }
    private val pluginFileOpener: (io.github.artcraftandroid.procraft.canvas.PluginFileAsk) -> Boolean = { pluginPickers.open(it) }

    /** The language the interface was made in (see [onRestart]). */
    private val language = LanguageFollower(this)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // the language picked for the app, else the system's (as the full interface reads it)
        language.made()
        // the log's file first, as the full interface starts it
        AppLog.start(this)
        // the graphics backend chosen by how the last runs ended, before the model is made
        AppStart.begin(this)
        // the interface reaches under the system bars and keeps clear of them by their insets
        enableEdgeToEdge()
        val model = vm
        model.openPluginFolderPicker = pluginFolderOpener
        model.pluginFiles.opener = pluginFileOpener
        setContent {
            PocketRoot(
                model,
                shareLog = { shareLog(this, model.viewModelScope) { model.tell(LOG_NOT_READY) } },
            ) { dir -> InterfaceSwitch.switch(this, InterfaceChoice.FULL, dir) }
        }
        // made again (turned, or the system ended the app meanwhile) or back from Recents, what it was started with was done
        if (InterfaceSwitch.askedNow(intent, savedInstanceState != null)) takeIn(intent)
    }

    /**
     * Back from the settings page (Help's Advanced settings) with another language picked there:
     * before Android 13, which makes an activity again for it only from 13, made again in it here,
     * the model and the artwork open kept.
     */
    override fun onRestart() {
        super.onRestart()
        language.backInSight()
    }

    /** The system short of memory, or the app out of sight: the canvas lets go of what it keeps only to be quicker. */
    override fun onTrimMemory(level: Int) {
        super.onTrimMemory(level)
        AppStart.trim(this, level, vm.session)
    }

    @Suppress("OVERRIDE_DEPRECATION", "DEPRECATION")
    override fun onLowMemory() {
        super.onLowMemory()
        AppStart.lowMemory(this)
    }

    override fun onStart() {
        super.onStart()
        AppStart.inFront(this)
    }

    override fun onMultiWindowModeChanged(isInMultiWindowMode: Boolean, newConfig: android.content.res.Configuration) {
        super.onMultiWindowModeChanged(isInMultiWindowMode, newConfig)
        DeviceWatch.tellWindow(this)
    }

    override fun onStop() {
        super.onStop()
        AppStart.outOfSight(this)
    }

    override fun onDestroy() {
        super.onDestroy()
        if (vm.openPluginFolderPicker === pluginFolderOpener) vm.openPluginFolderPicker = null
        if (vm.pluginFiles.opener === pluginFileOpener) vm.pluginFiles.opener = null
    }

    /** A finger on the interface keeps the pen's hover from it, for the canvas alone (see [io.github.artcraftandroid.procraft.canvas.PenHoversAside]). */
    private val penHovers = io.github.artcraftandroid.procraft.canvas.PenHoversAside()

    override fun dispatchTouchEvent(e: android.view.MotionEvent): Boolean {
        val passed = super.dispatchTouchEvent(e)
        // (after it is passed on: whether the canvas took it)
        penHovers.touched(e, vm.canvasTouching())
        return passed
    }

    override fun dispatchGenericMotionEvent(e: android.view.MotionEvent): Boolean {
        if (penHovers.takes(e)) return vm.canvasHover?.invoke(e) ?: true
        return super.dispatchGenericMotionEvent(e)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        takeIn(intent)
    }

    /**
     * What the interface was started with: an artwork the full one had open, the home screen's
     * Recent artwork, or a file opened with the app or shared to it.
     */
    private fun takeIn(intent: Intent?) {
        intent ?: return
        intent.getStringExtra(InterfaceSwitch.OPEN_ARTWORK)?.let { dir ->
            intent.removeExtra(InterfaceSwitch.OPEN_ARTWORK)
            vm.openFolder(dir)
            return
        }
        if (intent.action == io.github.artcraftandroid.procraft.gallery.RecentArtworkWidget.OPEN_RECENT) {
            intent.action = null
            vm.openMostRecent()
            return
        }
        val uri = when (intent.action) {
            Intent.ACTION_VIEW -> intent.data
            Intent.ACTION_SEND -> androidx.core.content.IntentCompat.getParcelableExtra(intent, Intent.EXTRA_STREAM, android.net.Uri::class.java)
            else -> null
        } ?: return
        // i18n: literal (where an import came from, for the log)
        val from = if (intent.action == Intent.ACTION_SEND) "another app's Share" else "another app's Open with"
        intent.action = null
        // brought in as Pocket's own Import does: an artwork to the gallery, brushes to the library,
        // a palette to the palettes, a plugin asked about here
        vm.importFiles(listOf(uri), from) { failed -> if (failed > 0) vm.tell(tr("A file couldn't be imported.")) }
    }
}
