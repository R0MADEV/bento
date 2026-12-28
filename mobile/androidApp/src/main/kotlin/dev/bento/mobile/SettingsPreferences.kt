package dev.bento.mobile

import android.content.Context
import dev.bento.mobile.domain.Preferences

/** The app's preferences in plain SharedPreferences: nothing in them is secret. */
class SettingsPreferences(context: Context) : Preferences {
    private val settings = context.getSharedPreferences("bento-preferences", Context.MODE_PRIVATE)

    override fun fontSize(): Int? = settings.getInt(FONT_SIZE, 0).takeIf { it > 0 }

    override fun keepFontSize(fontSize: Int) {
        settings.edit().putInt(FONT_SIZE, fontSize).apply()
    }

    override fun textScale(section: String): Float? = settings.getFloat(TEXT_SCALE + section, 0f).takeIf { it > 0f }

    override fun keepTextScale(section: String, scale: Float) {
        settings.edit().putFloat(TEXT_SCALE + section, scale).apply()
    }

    private companion object {
        const val FONT_SIZE = "fontSize"
        const val TEXT_SCALE = "textScale."
    }
}
