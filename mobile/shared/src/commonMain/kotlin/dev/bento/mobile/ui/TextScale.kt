package dev.bento.mobile.ui

import androidx.compose.foundation.layout.Row
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Density
import dev.bento.mobile.domain.Preferences
import dev.bento.mobile.resources.Res
import dev.bento.mobile.resources.text_larger
import dev.bento.mobile.resources.text_normal
import dev.bento.mobile.resources.text_smaller
import kotlin.math.round
import org.jetbrains.compose.resources.StringResource
import org.jetbrains.compose.resources.stringResource

/** One tap of a section's text size: smaller, as drawn, or larger. */
enum class TextStep(val label: String, val description: StringResource) {
    Down("A−", Res.string.text_smaller),
    Reset("A", Res.string.text_normal),
    Up("A+", Res.string.text_larger),
}

/** A section's text scale: tenths from 80 % to 200 %. */
object TextScale {
    const val MIN = 0.8f
    const val MAX = 2f
    private const val STEP = 0.1f

    fun next(scale: Float, step: TextStep): Float {
        val delta = when (step) {
            TextStep.Reset -> return 1f
            TextStep.Up -> STEP
            TextStep.Down -> -STEP
        }
        return within(round((scale + delta) * 10f) / 10f)
    }

    fun within(scale: Float): Float = scale.coerceIn(MIN, MAX)
}

/** The text scale of every section, as the A− / A+ in its top bar left it. A phone has no
 *  Cmd + / −; each section is scaled on its own and remembered in [preferences]. */
class TextScales(private val preferences: Preferences) {
    // Read while drawing: a step recomposes the section that shows it.
    private val changed = mutableStateMapOf<String, Float>()

    fun of(section: String): Float {
        val scale = changed[section] ?: preferences.textScale(section) ?: return 1f
        return TextScale.within(scale)
    }

    fun step(section: String, step: TextStep) {
        val scale = TextScale.next(of(section), step)
        changed[section] = scale
        preferences.keepTextScale(section, scale)
    }
}

/** The app's text scales, given by `BentoApp`; none (previews) leaves the text as it is. */
val LocalTextScales = staticCompositionLocalOf<TextScales?> { null }

/** A− / A / A+ for [section]'s text, for a top bar's actions. */
@Composable
fun TextSizeButtons(section: String) {
    val scales = LocalTextScales.current ?: return
    Row {
        for (step in TextStep.entries) {
            val description = stringResource(step.description)
            TextButton(onClick = { scales.step(section, step) }, modifier = Modifier.semantics { contentDescription = description }) {
                Text(step.label)
            }
        }
    }
}

/** [content] with [section]'s text scale: only the letters (sp) grow, the boxes measured in
 *  dp keep their size. */
@Composable
fun ScaledText(section: String, content: @Composable () -> Unit) {
    val scales = LocalTextScales.current
    if (scales == null) {
        content()
        return
    }
    val density = LocalDensity.current
    val scaled = Density(density.density, density.fontScale * scales.of(section))
    CompositionLocalProvider(LocalDensity provides scaled, content = content)
}
