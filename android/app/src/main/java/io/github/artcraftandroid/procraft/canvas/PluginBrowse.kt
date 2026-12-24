package io.github.artcraftandroid.procraft.canvas

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import io.github.artcraftandroid.procraft.core.PluginInfo
import io.github.artcraftandroid.procraft.core.PluginOffer
import io.github.artcraftandroid.procraft.core.PluginRegistryInterface
import io.github.artcraftandroid.procraft.core.PluginTurnedOff
import io.github.artcraftandroid.procraft.core.PluginUpdate
import io.github.artcraftandroid.procraft.core.RegistryList
import io.github.artcraftandroid.procraft.core.RegistryOffer
import io.github.artcraftandroid.procraft.core.RegistryPage
import io.github.artcraftandroid.procraft.core.RegistryShow
import io.github.artcraftandroid.procraft.core.RegistrySort
import io.github.artcraftandroid.procraft.tr
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * The plugin store as both interfaces browse it (docs/plugin-store.md): Browse's list, searched and
 * sorted, read again off the main thread; a plugin's page; a download offered on the import screen
 * ([offered]) and installed once it is accepted ([accept]). The core does the work ([registry]); this
 * holds what the screens show, and runs the calls that wait for the network on [io]. What can't be
 * done is [tell]ed; [installed] hears every install, so the plugins' list is read again; [keepOff]
 * (called on [io]) keeps a plugin turned off as broken as off, under the key given, for the next start:
 * on the disk by the time it returns, or false.
 */
class PluginBrowse(
    private val registry: PluginRegistryInterface,
    private val scope: CoroutineScope,
    private val tell: (String) -> Unit,
    private val offered: (PluginOffer) -> Unit,
    private val installed: () -> Unit,
    private val keepOff: (String) -> Boolean,
    private val io: CoroutineDispatcher = Dispatchers.IO,
) {
    /** The pictures on Browse's cards and on the page open. */
    val pictures = StorePictures(scope, io, read = { address -> registry.loadPicture(address)?.bytes })

    /** What Browse shows (its search, order and filter with it); none until it is first opened. */
    var list by mutableStateOf<RegistryList?>(null)
        private set

    /** The search typed (shown at once, ahead of the list read for it). */
    var query by mutableStateOf("")
        private set

    val sort: RegistrySort get() = list?.sort ?: RegistrySort.UPDATED
    val show: RegistryShow get() = list?.show ?: RegistryShow.ALL

    /** The list is being read again. */
    var reading by mutableStateOf(false)
        private set

    /** The plugin page open, if one is. */
    var page by mutableStateOf<RegistryPage?>(null)
        private set

    /** A download is under way (Install, Update or Install from URL). */
    var fetching by mutableStateOf(false)
        private set

    /** The updates known for the plugins installed: the Plugins page's Browse row says how many. */
    var updates by mutableStateOf(0)
        private set

    /** The installed plugins with an update, for their rows and Update all. */
    var updateList by mutableStateOf<List<PluginUpdate>>(emptyList())
        private set

    /** Update all is under way. */
    var updatingAll by mutableStateOf(false)
        private set

    /** What the Plugins page says on an installed plugin's row of its own: taken off the plugin list (by id). */
    var notes by mutableStateOf<Map<String, String>>(emptyMap())
        private set

    /** Install from URL's question shows, with what is typed in it. */
    var askingUrl by mutableStateOf(false)
        private set
    var urlText by mutableStateOf("")

    /** Whether the import screen shows one of the store's downloads (else a file's). */
    var offering = false
        private set

    /** Browse plugins' window is over the app. */
    var windowOpen by mutableStateOf(false)
        private set

    /** The Plugins page's Browse plugins: its window comes up over the app, with all the plugins. */
    fun openWindow() {
        enter()
        windowOpen = true
    }

    /** The window closed: the cross, a tap beside it, or Back from its list. A page open goes with it ([windowGone]). */
    fun closeWindow() {
        windowOpen = false
    }

    /** Back or Escape: from a plugin's page to the list, from the list out of the window. False with no window open. */
    fun back(): Boolean {
        if (!windowOpen) return false
        when {
            pictures.opened != null -> pictures.close()
            page != null -> closePage()
            else -> closeWindow()
        }
        return true
    }

    /** The window has left the screen: closed (not only drawn anew, the screen turned), its page is done with. */
    fun windowGone() {
        if (windowOpen) return
        if (page != null) closePage()
        pageGone()
    }

    /** Browse opened: the list kept at once, then read again (if it's over an hour old) with the updates. */
    fun open() {
        runCatching { registry.comeBack() }.getOrNull()?.let(::shown)
        refresh(force = false)
    }

    /** The list read again, and the installed plugins' releases for updates. */
    fun refresh(force: Boolean = true) {
        if (reading) return
        reading = true
        scope.launch {
            val (read, off) = withContext(io) { runCatching { registry.refresh(force) }.getOrNull() to turnedOff { registry.takeTurnedOff() } }
            reading = false
            if (read != null) shown(read)
            words(off)?.let(tell)
        }
    }

    private fun shown(read: RegistryList) {
        list = read
        query = read.query
        updates = read.updates.toInt()
        readUpdates()
    }

    /** The updates and the rows' notes as kept, read off the main thread (files). */
    private fun readUpdates() {
        scope.launch {
            val (found, removed) = withContext(io) { runCatching { registry.updates() }.getOrNull() to runCatching { registry.removedNotes() }.getOrNull() }
            updateList = found ?: emptyList()
            if (found != null) updates = found.size
            notes = (removed ?: emptyList()).associate { it.id to it.text }
        }
    }

    /** What the core turned off as broken ([ask]), kept as off at once: on [io], so it is kept even if this screen goes meanwhile. */
    private fun turnedOff(ask: () -> List<PluginTurnedOff>): List<PluginTurnedOff> = (runCatching(ask).getOrNull() ?: emptyList()).also(::keep)

    /** The plugins turned [off] kept as off, and only then the core told it is done with them: the app killed between, the next start turns them off and tells it again. */
    private fun keep(off: List<PluginTurnedOff>) {
        val kept = off.filter { keepOff(it.onKey) }.map { it.id }
        if (kept.isNotEmpty()) runCatching { registry.offKept(kept) }
    }

    /** The plugins turned [off] as one message (the plugins are read again); none if none were. */
    private fun words(off: List<PluginTurnedOff>): String? {
        if (off.isEmpty()) return null
        installed()
        return off.joinToString("\n") { it.said }
    }

    /**
     * The app has started: what the list kept says is broken is turned off (no network), and told once. It is off by
     * the time this returns, so call it before an artwork opens (that starts the plugins): the core reads two small
     * files for it, and what is slow (keeping it as off) is done on [io].
     */
    fun start() {
        val off = runCatching { registry.turnOffBroken() }.getOrNull() ?: emptyList()
        scope.launch {
            if (off.isNotEmpty()) withContext(io) { keep(off) }
            words(off)?.let(tell)
            readUpdates()
        }
    }

    fun search(text: String) {
        query = text
        runCatching { registry.search(text) }.getOrNull()?.let(::shown)
    }

    /** Browse in the order [by], kept for the next run. */
    fun sortBy(by: RegistrySort) {
        runCatching { registry.sortBy(by) }.getOrNull()?.let(::shown)
    }

    /** All the plugins, those installed or those not, for this visit to Browse. */
    fun show(which: RegistryShow) {
        runCatching { registry.show(which) }.getOrNull()?.let(::shown)
    }

    /** Browse is opened from the Plugins page: it starts with all of them, on the list. */
    private fun enter() {
        if (page != null) closePage()
        if (show != RegistryShow.ALL) show(RegistryShow.ALL)
    }

    /** Check for updates (the Plugins page's): the list and the installed plugins' releases read again, and how many updates there are told. */
    fun checkUpdates() {
        if (reading) return
        reading = true
        scope.launch {
            val (said, off) = withContext(io) { runCatching { registry.checkUpdates() }.getOrNull() to turnedOff { registry.takeTurnedOff() } }
            reading = false
            runCatching { registry.list() }.getOrNull()?.let(::shown)
            tell(listOfNotNull(said ?: tr("Couldn't check for updates."), words(off)).joinToString("\n"))
        }
    }

    /** Plugin [id]'s page: what is kept at once, then its release and README read again. */
    fun openPage(id: String) {
        pictures.leavePage()
        page = runCatching { registry.page(id) }.getOrNull()
        scope.launch {
            val read = withContext(io) { runCatching { registry.loadPage(id) }.getOrNull() }
            if (read != null && page?.card?.id == id) page = read
        }
    }

    /**
     * Back on the list from a plugin's page: what was installed or removed there now comes or goes by [show]. Its
     * pictures stay until it has left the screen ([pageGone]).
     */
    fun closePage() {
        pictures.close()
        page = null
        if (list != null) runCatching { registry.comeBack() }.getOrNull()?.let(::shown)
    }

    /** The page closed has left the screen (unless one is open again): its pictures go. */
    fun pageGone() {
        if (page == null) pictures.leavePage()
    }

    /** Listed plugin [id]'s newest release downloaded and offered on the import screen. */
    fun install(id: String) = download { it.offer(id) }

    /** Installed plugin [id]'s update downloaded and offered on the import screen (from the list, or where it came from). */
    fun update(id: String) {
        if (!updatingAll) download { it.offerUpdate(id) }
    }

    /** Update all: each update installed, one failing doesn't stop the rest; what was done and which failed is told. */
    fun updateAll() {
        if (updatingAll || fetching) return
        updatingAll = true
        scope.launch {
            val report = withContext(io) { runCatching { registry.updateAll() }.getOrNull() }
            updatingAll = false
            installed()
            tell(report?.said ?: tr("The plugins couldn't be updated."))
        }
    }

    fun askUrl() {
        urlText = ""
        askingUrl = true
    }

    fun cancelUrl() {
        askingUrl = false
    }

    /** What Install from URL was given, downloaded and offered on the import screen. */
    fun installUrl() {
        askingUrl = false
        val text = urlText
        download { it.offerUrl(text) }
    }

    private fun download(ask: (PluginRegistryInterface) -> RegistryOffer) {
        if (fetching) return
        fetching = true
        scope.launch {
            val got = withContext(io) { runCatching { ask(registry) }.getOrNull() }
            fetching = false
            val refused = got?.offer?.refused
            when {
                got == null -> tell(tr("This plugin couldn't be downloaded."))
                refused != null -> tell(refused)
                else -> {
                    offering = true
                    offered(got.offer)
                }
            }
        }
    }

    /** The import screen accepted the store's download: installed (off, unless an update of one that is on). What to say, if anything. */
    fun accept(): String? {
        offering = false
        val said = runCatching { registry.install() }.getOrElse { tr("This plugin couldn't be installed.") }
        installed()
        changed()
        return said
    }

    /** The import screen let the store's download go. */
    fun decline() {
        offering = false
        runCatching { registry.decline() }
    }

    /** Plugin [id] removed on the Plugins page: the store forgets where it came from. */
    fun removed(id: String) {
        runCatching { registry.forget(id) }
        changed()
    }

    /** The plugins as the store was last read for them: each one's id, version and whether it's on, and Restricted mode. */
    private var followed: Pair<List<Triple<String, String, Boolean>>, Boolean>? = null

    /**
     * The plugins changed, and are [plugins] now: the store read again only if one was turned on or off, installed,
     * updated or removed, or Restricted mode changed; not for a value set (a slider sets one at every step).
     */
    fun follow(plugins: List<PluginInfo>, restricted: Boolean) {
        val now = plugins.map { Triple(it.id, it.version, it.on) } to restricted
        if (now == followed) return
        followed = now
        changed()
    }

    /** A plugin turned on or off, installed or removed: what Browse and the page show read again. */
    fun changed() {
        if (list != null) runCatching { registry.list() }.getOrNull()?.let(::shown) else readUpdates()
        page?.card?.id?.let { id -> page = runCatching { registry.page(id) }.getOrNull() ?: page }
    }

    /** The updates known, counted off the main thread, for the Plugins page's Browse row. */
    fun countUpdates() {
        scope.launch {
            withContext(io) { runCatching { registry.updatesKnown() }.getOrNull() }?.let { updates = it.toInt() }
            readUpdates()
        }
    }
}
