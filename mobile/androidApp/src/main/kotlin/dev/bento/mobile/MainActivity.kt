package dev.bento.mobile

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import dev.bento.mobile.ui.BentoApp

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        val store = KeystorePairingStore(applicationContext)
        val preferences = SettingsPreferences(applicationContext)
        setContent { BentoApp(store, preferences) }
    }
}
