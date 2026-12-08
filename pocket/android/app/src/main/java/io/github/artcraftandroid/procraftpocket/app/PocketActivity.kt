package io.github.artcraftandroid.procraftpocket.app

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import io.github.artcraftandroid.procraftpocket.PocketRoot

/** The app's one activity: it hosts Pocket's interface. */
class PocketActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // the interface reaches under the system bars and keeps clear of them by their insets
        enableEdgeToEdge()
        setContent { PocketRoot() }
    }
}
