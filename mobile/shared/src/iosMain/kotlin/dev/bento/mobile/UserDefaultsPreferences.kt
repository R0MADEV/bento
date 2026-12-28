package dev.bento.mobile

import dev.bento.mobile.domain.Preferences
import platform.Foundation.NSUserDefaults

/** The app's preferences in plain UserDefaults: nothing in them is secret. */
internal object UserDefaultsPreferences : Preferences {
    private const val FONT_SIZE = "fontSize"
    private const val TEXT_SCALE = "textScale."
    private val defaults get() = NSUserDefaults.standardUserDefaults

    override fun fontSize(): Int? = defaults.integerForKey(FONT_SIZE).toInt().takeIf { it > 0 }

    override fun keepFontSize(fontSize: Int) = defaults.setInteger(fontSize.toLong(), FONT_SIZE)

    override fun textScale(section: String): Float? = defaults.floatForKey(TEXT_SCALE + section).takeIf { it > 0f }

    override fun keepTextScale(section: String, scale: Float) = defaults.setFloat(scale, TEXT_SCALE + section)
}
