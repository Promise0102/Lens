package com.doraemon.windsend.ui.rust

import android.animation.ValueAnimator
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.drawable.ColorDrawable
import android.view.ViewGroup.LayoutParams
import android.view.Window
import android.view.WindowManager
import android.widget.LinearLayout
import android.widget.ScrollView
import androidx.activity.ComponentDialog

/** One Android window for Rust prompts and editor forms. Native scrolling
 * keeps the active control reachable with an IME or large type. */
internal abstract class DialogSurface(protected val feed: NativeFeed) : ComponentDialog(feed.context) {
    val res = feed.res
    protected val painter = feed.painter
    protected var widthLimit = 0
    protected fun px(dp: Int) = feed.px(dp)
    protected val body = LinearLayout(context).apply {
        orientation = LinearLayout.VERTICAL
        layoutDirection = res.configuration.layoutDirection
    }
    private val scroll = object : ScrollView(context) {
        init {
            addView(body, LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT)
            layoutDirection = res.configuration.layoutDirection
        }
        override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
            val available = (MeasureSpec.getSize(widthMeasureSpec) - px(32)).coerceAtLeast(0)
            val width = if (MeasureSpec.getMode(widthMeasureSpec) == MeasureSpec.UNSPECIFIED) widthLimit
                else minOf(widthLimit, available)
            super.onMeasure(MeasureSpec.makeMeasureSpec(width, MeasureSpec.EXACTLY), heightMeasureSpec)
        }
        override fun draw(canvas: Canvas) {
            val save = canvas.save()
            canvas.translate(scrollX.toFloat(), scrollY.toFloat())
            painter.draw(canvas, this, feed.edge, 6, feed.incoming, feed.ink)
            canvas.restoreToCount(save)
            super.draw(canvas)
        }
    }
    private var motion: ValueAnimator? = null

    init {
        requestWindowFeature(Window.FEATURE_NO_TITLE)
        window?.setBackgroundDrawable(ColorDrawable(Color.TRANSPARENT))
        window?.setWindowAnimations(0)
        @Suppress("DEPRECATION")
        window?.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE)
        setContentView(scroll, LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT))
        setCanceledOnTouchOutside(true)
    }

    override fun onStart() {
        super.onStart()
        if (!ValueAnimator.areAnimatorsEnabled()) return
        motion = ValueAnimator.ofFloat(0f, 1f).apply {
            duration = RustUi.motion(28, 0f, 0f, 0f).toLong()
            setInterpolator { RustUi.easing(it) }
            addUpdateListener {
                scroll.alpha = it.animatedValue as Float
                val scale = RustUi.motion(31, scroll.alpha, 0f, 0f)
                scroll.scaleX = scale
                scroll.scaleY = scale
            }
            start()
        }
    }

    override fun onStop() {
        motion?.end()
        motion = null
        super.onStop()
    }
}
