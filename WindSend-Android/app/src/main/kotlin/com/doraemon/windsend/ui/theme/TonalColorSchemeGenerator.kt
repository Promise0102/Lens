package com.doraemon.windsend.ui.theme

import androidx.compose.material3.ColorScheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.bit

/** The 36 Material roles are generated together in Rust. Keep platform-only defaults
 * for roles outside this palette, such as the fixed-on-accent Material extensions. */
internal object TonalColorSchemeGenerator {
    fun generate(seed: Color, darkTheme: Boolean, baseline: Boolean = false): ColorScheme {
        val roles = RustUi.page(49, intArrayOf(seed.toArgb(), darkTheme.bit(), baseline.bit()))
        val defaults = if (darkTheme) darkColorScheme() else lightColorScheme()
        return defaults.copy(
            primary = Color(roles[0]),
            onPrimary = Color(roles[1]),
            primaryContainer = Color(roles[2]),
            onPrimaryContainer = Color(roles[3]),
            inversePrimary = Color(roles[4]),
            secondary = Color(roles[5]),
            onSecondary = Color(roles[6]),
            secondaryContainer = Color(roles[7]),
            onSecondaryContainer = Color(roles[8]),
            tertiary = Color(roles[9]),
            onTertiary = Color(roles[10]),
            tertiaryContainer = Color(roles[11]),
            onTertiaryContainer = Color(roles[12]),
            background = Color(roles[13]),
            onBackground = Color(roles[14]),
            surface = Color(roles[15]),
            onSurface = Color(roles[16]),
            surfaceVariant = Color(roles[17]),
            onSurfaceVariant = Color(roles[18]),
            surfaceTint = Color(roles[19]),
            inverseSurface = Color(roles[20]),
            inverseOnSurface = Color(roles[21]),
            error = Color(roles[22]),
            onError = Color(roles[23]),
            errorContainer = Color(roles[24]),
            onErrorContainer = Color(roles[25]),
            outline = Color(roles[26]),
            outlineVariant = Color(roles[27]),
            scrim = Color(roles[28]),
            surfaceBright = Color(roles[29]),
            surfaceDim = Color(roles[30]),
            surfaceContainerLowest = Color(roles[31]),
            surfaceContainerLow = Color(roles[32]),
            surfaceContainer = Color(roles[33]),
            surfaceContainerHigh = Color(roles[34]),
            surfaceContainerHighest = Color(roles[35]),
        )
    }
}
