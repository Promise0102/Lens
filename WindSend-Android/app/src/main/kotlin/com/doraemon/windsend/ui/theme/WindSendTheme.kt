package com.doraemon.windsend.ui.theme

import com.doraemon.windsend.ui.rust.rustTypography
import android.os.Build
import androidx.annotation.StringRes
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import com.doraemon.windsend.R
import com.doraemon.windsend.ui.rust.CanvasEnvironment
import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.bit

enum class ThemePreference {
    FOLLOW_SYSTEM,
    LIGHT,
    DARK,
}

/**
 * Full 18-color Material 3 seed palette matching Flutter WindSend's `AppColorSeed` options,
 * alongside optional Android 12+ Material You dynamic color.
 */
enum class AppColorSeed(@param:StringRes val labelRes: Int, val seedColor: Color) {
    BASELINE(R.string.color_seed_baseline, Color(0xFF6750A4)),
    MINT_GREEN(R.string.color_seed_mint_green, Color(0xFF98FB98)),
    SKY_BLUE(R.string.color_seed_sky_blue, Color(0xFF87CEEB)),
    SOFT_PINK(R.string.color_seed_soft_pink, Color(0xFFFFC0CB)),
    LIGHT_LAVENDER(R.string.color_seed_light_lavender, Color(0xFFB2A2E8)),
    INDIGO(R.string.color_seed_indigo, Color(0xFF3F51B5)),
    BLUE(R.string.color_seed_blue, Color(0xFF2196F3)),
    TEAL(R.string.color_seed_teal, Color(0xFF009688)),
    GREEN(R.string.color_seed_green, Color(0xFF4CAF50)),
    YELLOW(R.string.color_seed_yellow, Color(0xFFFFEB3B)),
    AMBER(R.string.color_seed_amber, Color(0xFFFFC107)),
    LIME(R.string.color_seed_lime, Color(0xFFCDDC39)),
    ORANGE(R.string.color_seed_orange, Color(0xFFFF9800)),
    DEEP_ORANGE(R.string.color_seed_deep_orange, Color(0xFFFF5722)),
    PINK(R.string.color_seed_pink, Color(0xFFE91E63)),
    PURPLE(R.string.color_seed_purple, Color(0xFF9C27B0)),
    DEEP_PURPLE(R.string.color_seed_deep_purple, Color(0xFF673AB7)),
    RED(R.string.color_seed_red, Color(0xFFF44336)),
    ;

    fun colorScheme(darkTheme: Boolean): ColorScheme {
        return TonalColorSchemeGenerator.generate(seed = seedColor, darkTheme = darkTheme)
    }
}

// On screens that switch themes in place, let Scaffold paint the bar and the body in
// the same frame. Material's scroll-color animation otherwise trails the new foreground.
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun scaffoldTopBarColors() = TopAppBarDefaults.topAppBarColors(
    containerColor = Color.Transparent,
    scrolledContainerColor = Color.Transparent,
)

@Composable
fun WindSendTheme(
    themePreference: ThemePreference,
    colorSeed: AppColorSeed,
    useDynamicColor: Boolean,
    content: @Composable (dark: Boolean) -> Unit,
) {
    val systemDark = isSystemInDarkTheme()
    val plan = remember(themePreference, systemDark, useDynamicColor, colorSeed) {
        RustUi.page(50, intArrayOf(
            themePreference.ordinal, systemDark.bit(), useDynamicColor.bit(), Build.VERSION.SDK_INT,
            (colorSeed == AppColorSeed.BASELINE).bit(),
        ))
    }
    val darkTheme = plan[0] != 0
    val context = LocalContext.current
    val colorScheme = if (plan[1] != 0 && Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
        if (darkTheme) dynamicDarkColorScheme(context) else dynamicLightColorScheme(context)
    } else {
        remember(colorSeed, darkTheme, plan[2]) {
            TonalColorSchemeGenerator.generate(colorSeed.seedColor, darkTheme, plan[2] != 0)
        }
    }
    MaterialTheme(
        typography = rustTypography(),
        colorScheme = colorScheme,
        content = { CanvasEnvironment { content(darkTheme) } },
    )
}
