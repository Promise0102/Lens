package com.doraemon.windsend.ui.settings

import android.content.res.Resources
import android.view.Gravity
import android.view.View
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ScrollView
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.view.doOnLayout
import com.doraemon.windsend.R
import com.doraemon.windsend.ui.rust.NativeFeed
import com.doraemon.windsend.ui.rust.PanelView
import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.ThreadControl
import com.doraemon.windsend.ui.rust.UiAction
import com.doraemon.windsend.ui.rust.render

internal const val DISABLED_CONTENT_ALPHA = 0.38f

/** Descriptors are keyed by resource ID. Inserting the permission row or
 * removing a busy indicator must not steal another control's focus. */
internal class SettingsRows(private val res: Resources) {
    internal class Row(
        val id: Int, val kind: String, val detail: String = "", val glyph: String? = null,
        val actions: List<UiAction> = emptyList(), val checked: Boolean = false, val fields: List<String> = emptyList(),
        val error: Boolean = false, val success: Boolean = false, val value: Int = 0, val commit: ((Int) -> Unit)? = null,
    )
    val rows = ArrayList<Row>()
    fun heading(title: Int) { rows.add(Row(title, "heading")) }
    fun threads(title: Int, count: Int, commit: (Int) -> Unit) {
        rows.add(Row(title, "threads", value = count, commit = commit))
    }
    fun connection(actions: List<UiAction>, fields: List<String>) {
        rows.add(Row(R.string.pairing_field_name, "connection", actions = actions, fields = fields))
    }
    fun busy() { rows.add(Row(-1, "busy")) }
    fun navigate(title: Int, glyph: String, detail: String, reset: (() -> Unit)? = null,
                 enabled: Boolean = true, error: Boolean = false, success: Boolean = false, onClick: () -> Unit) {
        val actions = buildList {
            add(UiAction("main", enabled = enabled, tap = onClick))
            if (reset != null) add(UiAction("reset", res.getString(R.string.settings_save_dir_reset), tap = reset))
        }
        rows.add(Row(title, "row", detail, glyph, actions, error = error, success = success))
    }
    fun toggle(title: Int, glyph: String, checked: Boolean, detail: String = "",
               enabled: Boolean = true, info: UiAction? = null, change: (Boolean) -> Unit) {
        rows.add(Row(title, "toggle", detail, glyph,
            listOfNotNull(info, UiAction("main", enabled = enabled) { change(!checked) }), checked))
    }
}

internal class PreferenceWindow(
    private val feed: NativeFeed, title: Int, saved: IntArray, margin: Int, gap: Int,
) : LinearLayout(feed.context) {
    private val res = feed.res
    private val spec = RustUi.page(79, intArrayOf(res.configuration.screenWidthDp, feed.scale, margin, gap))
    private val toolbar = PanelView(context)
    private val caption = res.getString(title)
    private val views = HashMap<Int, View>()
    private val body = object : LinearLayout(context) {
        override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
            val width = MeasureSpec.getSize(widthMeasureSpec).coerceAtMost(feed.px(spec[0]))
            super.onMeasure(MeasureSpec.makeMeasureSpec(width, MeasureSpec.EXACTLY), heightMeasureSpec)
        }
    }

    init {
        orientation = VERTICAL
        layoutDirection = res.configuration.layoutDirection
        setBackgroundColor(feed.surface)
        addView(toolbar)
        body.orientation = VERTICAL
        val inset = feed.px(spec[1])
        body.setPadding(inset, inset, inset, inset)
        val scroll = ScrollView(context)
        scroll.addView(body, FrameLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT, Gravity.CENTER_HORIZONTAL))
        val restore = saved[0]
        scroll.doOnLayout {
            scroll.scrollTo(0, restore)
            scroll.setOnScrollChangeListener { _, _, y, _, _ -> saved[0] = y }
        }
        addView(scroll, LayoutParams(MATCH_PARENT, 0, 1f))
    }

    fun bind(back: () -> Unit, rows: List<SettingsRows.Row>) {
        toolbar.render(feed.style, "toolbar", caption,
            actions = listOf(UiAction("back", res.getString(R.string.common_back), tap = back)))
        val kept = rows.mapTo(HashSet()) { it.id }
        check(kept.size == rows.size)
        for (id in views.keys - kept) body.removeView(views.remove(id))
        rows.forEachIndexed { index, row ->
            val view = views.getOrPut(row.id) {
                when (row.kind) {
                    "heading" -> feed.text(6, feed.accent, heading = true).apply {
                        setPadding(feed.px(spec[3]), 0, feed.px(spec[3]), 0)
                        text = res.getString(row.id)
                    }
                    "busy" -> feed.Spinner()
                    "threads" -> ThreadControl(feed, row.id, spec)
                    else -> PanelView(context)
                }
            }
            when (view) {
                is ThreadControl -> view.bind(row.value, checkNotNull(row.commit))
                is PanelView -> view.render(feed.style, row.kind,
                    if (row.kind == "connection") "" else res.getString(row.id), row.detail, glyph = row.glyph,
                    actions = row.actions, open = row.checked, fields = row.fields, error = row.error, connected = row.success)
            }
            check(body.getChildAt(index) === view || view.parent == null)
            if (view.parent == null) {
                val params = LayoutParams(MATCH_PARENT, WRAP_CONTENT)
                params.topMargin = if (index == 0) 0 else feed.px(if (row.kind == "heading") spec[1] else spec[2])
                body.addView(view, index, params)
            }
        }
    }
}

@Composable
internal fun ShowPreferences(title: Int, back: () -> Unit, rows: SettingsRows, account: String? = null,
                             margin: Int = 16, gap: Int = 8) {
    val res = LocalResources.current
    val scheme = MaterialTheme.colorScheme
    val saved = rememberSaveable(account) { intArrayOf(0) }
    key(res, scheme, account) {
        AndroidView(
            factory = { PreferenceWindow(NativeFeed(it, res, scheme), title, saved, margin, gap) },
            update = { it.bind(back, rows.rows) },
            modifier = Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.safeDrawing),
        )
    }
}
