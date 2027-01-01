package com.doraemon.windsend.platform

import android.content.Context
import com.doraemon.windsend.ui.rust.RustUi
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import androidx.core.graphics.ColorUtils
import androidx.annotation.ColorInt
import androidx.annotation.DrawableRes
import androidx.core.content.ContextCompat
import androidx.core.graphics.createBitmap

private const val ADAPTIVE_ICON_DP = 108
// Direct Share publishes a batch of small badges. Keep its raster budget independent
// of the density-scaled artwork requested for individual home screen icons.
internal const val SHARE_BADGE_PX = 108

// Launchers and the Sharesheet apply their own masks. Keep the glyph inside the safe zone.
internal fun Context.shortcutSymbolBitmap(
    @DrawableRes glyph: Int,
    @ColorInt background: Int,
    @ColorInt foreground: Int? = null,
    sizePx: Int = adaptiveIconSizePx(),
): Bitmap {
    val bitmap = shortcutBackground(background, sizePx)
    val canvas = Canvas(bitmap)
    val bounds = intArrayOf(bitmap.width, 0, 0, 0, 0)
    val contrast = if (foreground != null) 0f else ColorUtils.calculateContrast(Color.WHITE, background).toFloat()
    RustUi.place(23, contrast, bounds)
    requireNotNull(ContextCompat.getDrawable(this, glyph)).mutate().apply {
        setTint(foreground ?: if (bounds[2] != 0) Color.WHITE else Color.BLACK)
        setBounds(bounds[0], bounds[0], bounds[1], bounds[1])
        draw(canvas)
    }
    return bitmap
}

private fun Context.adaptiveIconSizePx() = (ADAPTIVE_ICON_DP * resources.displayMetrics.density).toInt()

internal fun Context.shortcutBackground(@ColorInt color: Int, sizePx: Int = adaptiveIconSizePx()): Bitmap =
    createBitmap(sizePx, sizePx).apply { eraseColor(color) }
