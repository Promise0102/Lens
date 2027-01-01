package com.doraemon.windsend.ui.backup

import android.graphics.Canvas
import android.text.InputType
import android.text.TextUtils
import android.text.method.PasswordTransformationMethod
import android.view.Gravity
import android.view.View
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.view.inputmethod.EditorInfo
import android.widget.LinearLayout
import android.widget.ScrollView
import androidx.core.widget.doAfterTextChanged
import com.doraemon.windsend.R
import com.doraemon.windsend.ui.rust.NativeFeed
import com.doraemon.windsend.ui.rust.PanelStyle
import com.doraemon.windsend.ui.rust.PanelView
import com.doraemon.windsend.ui.rust.TaggedEditor
import com.doraemon.windsend.ui.rust.UiAction
import com.doraemon.windsend.ui.rust.render

/** Only IME state and the opaque session hold editable contents. Neither
 * Android hierarchy state, the Rust model nor scroll restoration contains them. */
internal class BackupFormWindow(
    private val feed: NativeFeed,
    private val theme: PanelStyle,
    private val scroll: IntArray,
) : ScrollView(feed.context) {
    private val res = feed.res
    private val column = LinearLayout(context).apply { orientation = LinearLayout.VERTICAL }
    private val fields = Array(11) { if (it == 7 || it == 8) Secret() else PanelView(context) }
    private val password get() = fields[7] as Secret
    private val confirmation get() = fields[8] as Secret
    private var restore = true
    private var seen: BackupNotice? = null

    init {
        isSaveEnabled = false
        isFocusableInTouchMode = true
        clipToPadding = false
        layoutDirection = res.configuration.layoutDirection
        setOnScrollChangeListener { _, _, y, _, _ -> if (isAttachedToWindow) scroll[0] = y }
        addView(column, MATCH_PARENT, WRAP_CONTENT)
        for (view in fields) column.addView(view, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply {
            bottomMargin = feed.size(11)
        })
    }

    fun bind(
        session: BackupSession, page: IntArray, count: Int, unreadable: Boolean, bottom: Int,
        open: () -> Unit, diagnostics: (String) -> Unit, home: (() -> Unit)?,
    ) {
        val edge = feed.size(1)
        setPadding(edge, edge, edge, bottom)
        val selected = page[10] != 0
        val active = page[9] != 0
        importantForAccessibility = if (active) IMPORTANT_FOR_ACCESSIBILITY_AUTO else IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
        val available = page[4] != 0
        val canSubmit = page[7] != 0
        val locked = session.step as? BackupStep.Unlock
        val changedNotice = session.notice !== seen
        seen = session.notice
        val nodes = page.drop(11)
        for (i in fields.indices) fields[i].visibility = if (i in nodes) VISIBLE else GONE
        fun panel(id: Int) = fields[id] as PanelView
        fun label(id: Int) = res.getString(id)
        fun submit() {
            if (!canSubmit || session.isWorking || !isAttachedToWindow) return
            if (locked != null) {
                if (session.step === locked && password.matches(session.unlockPassword)) session.unlock()
            } else if (session.step === BackupStep.Start && (!session.encrypt ||
                (password.matches(session.exportPassword) && confirmation.matches(session.exportConfirmation) &&
                    session.exportPassword.isNotBlank() && session.exportPassword == session.exportConfirmation))) {
                session.prepare(available)
            }
        }
        if (7 !in nodes) password.clear()
        if (8 !in nodes) confirmation.clear()
        for (id in nodes) when (id) {
            0 -> session.notice?.let { notice ->
                val warning = (notice as? BackupNotice.Restored)?.isWarning == true
                val message = when (notice) {
                    BackupNotice.Exported -> label(R.string.backup_saved)
                    is BackupNotice.Restored -> listOfNotNull(label(notice.headline),
                        res.getString(R.string.backup_counts,notice.added,notice.updated,notice.skipped).takeIf { notice.showCounts },
                        label(R.string.backup_settings_restored).takeIf { notice.settingsRestored }).joinToString("\n")
                }
                val action = when (val command = resolveBackupNoticeAction(notice, home != null)) {
                    is BackupNoticeAction.OpenDiagnostics -> UiAction("diagnostics",
                        label(R.string.feedback_action_diagnostics), active) { diagnostics(command.opId) }
                    BackupNoticeAction.ReturnHome -> UiAction("home", label(R.string.backup_return_home),active) { home?.invoke() }
                    null -> null
                }
                panel(id).render(theme,"summary", message, error=warning, actions=listOfNotNull(action))
            }
            1 -> panel(id).render(theme,"summary", label(R.string.backup_unreadable_devices_notice),error=true)
            2 -> panel(id).render(theme,"row", label(R.string.backup_open),label(R.string.backup_open_hint),
                glyph="download",actions=listOf(UiAction("main", enabled=active, tap=open)))
            3 -> panel(id).render(theme,"summary",label(if (locked != null) R.string.backup_locked else R.string.backup_create))
            4 -> panel(id).render(theme,"toggle",
                if (unreadable) label(R.string.backup_devices_unavailable) else res.getString(R.string.backup_devices,count),
                label(R.string.backup_devices_hint),open=selected,
                actions=listOf(UiAction("main",enabled=active && available) { session.updateIncludeDevices(!selected) }))
            5 -> panel(id).render(theme,"toggle",label(R.string.backup_settings),label(R.string.backup_settings_hint),
                open=session.includeSettings,actions=listOf(UiAction("main",enabled=active) {
                    session.updateIncludeSettings(!session.includeSettings) }))
            6 -> panel(id).render(theme,"toggle",label(R.string.backup_encryption),glyph="key",
                open=session.encrypt,actions=listOf(UiAction("main",enabled=active) { session.updateEncrypt(!session.encrypt) }))
            7 -> if (locked != null) password.bind(R.string.backup_password, session.unlockPassword, active, false,
                session::updateUnlockPassword, ::submit)
            else password.bind(R.string.backup_password, session.exportPassword, active, true,
                session::updateExportPassword) { confirmation.focus() }
            8 -> confirmation.bind(R.string.backup_confirm_password,session.exportConfirmation, active, false,
                session::updateExportConfirmation,::submit)
            9 -> if (page[8] != 0) panel(id).render(theme,"summary",
                label(if (page[8] == 2) R.string.backup_mismatch else R.string.backup_password_hint),error=page[8]==2)
            else plainBackupWarningOrNull(selected,session.includeSettings)?.let {
                panel(id).render(theme,"summary",label(it.messageRes),error=it.containsSecrets) }
            10 -> panel(id).render(theme,"action",actions=listOf(UiAction("filled",
                label(if (locked != null) R.string.backup_unlock else R.string.backup_destination), canSubmit, tap=::submit)))
        }
        if (restore || changedNotice && seen != null) {
            val offset = if (restore) scroll[0] else 0
            restore = false
            post { if (isAttachedToWindow) scrollTo(0,offset) }
        }
    }

    fun release() {
        scroll[0] = scrollY
        password.clear()
        confirmation.clear()
    }

    private inner class Secret : LinearLayout(feed.context) {
        private val reveal = feed.Art()
        private val input = object : TaggedEditor(feed.context) {
            override val allowClipboard get() = transformationMethod == null
            override fun onDraw(canvas: Canvas) {
                val save = canvas.save()
                canvas.translate(scrollX.toFloat(),scrollY.toFloat())
                feed.painter.draw(canvas,this,feed.edge,22,feed.notice,feed.ink,phase=14f)
                canvas.restoreToCount(save)
                super.onDraw(canvas)
            }
        }
        private var changed: ((String) -> Unit)? = null
        private var done: (() -> Unit)? = null
        init {
            gravity = Gravity.CENTER_VERTICAL
            input.apply {
                background = null
                isSaveEnabled = false
                importantForAutofill = IMPORTANT_FOR_AUTOFILL_NO
                isSingleLine = true
                inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD or
                    InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
                textLocales = res.configuration.locales
                textSize = 16f
                minimumHeight = feed.size(3)
                setPadding(feed.size(12),0,feed.size(12),0)
                setTextColor(feed.ink)
                setHintTextColor(feed.muted)
                doAfterTextChanged { changed?.invoke(it.toString()) }
                setOnEditorActionListener { _, action, _ ->
                    if (isEnabled && (action == EditorInfo.IME_ACTION_DONE || action == EditorInfo.IME_ACTION_NEXT)) {
                        done?.invoke()
                        true
                    } else false
                }
            }
            addView(input, LayoutParams(0, WRAP_CONTENT,1f))
            addView(reveal,feed.size(3),feed.size(3))
            mask(true)
        }
        fun bind(label: Int, value: String, active: Boolean, next: Boolean, change: (String)->Unit, submit: ()->Unit) {
            changed = null
            input.hint = res.getString(label)
            input.imeOptions = EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING or EditorInfo.IME_FLAG_NO_EXTRACT_UI or
                if (next) EditorInfo.IME_ACTION_NEXT else EditorInfo.IME_ACTION_DONE
            if (!TextUtils.equals(value,input.text)) {
                input.setText(value)
                input.setSelection(value.length)
            }
            if (!active && input.transformationMethod == null) mask(true)
            input.isEnabled = active
            reveal.isEnabled = active
            changed = change.takeIf { active }
            done = submit.takeIf { active }
        }
        fun matches(value: String) = TextUtils.equals(value,input.text)
        fun focus() = input.requestFocus()
        fun clear() {
            changed = null
            done = null
            if (input.length() > 0) input.text.clear()
            if (input.transformationMethod == null) mask(true)
        }
        private fun mask(hidden: Boolean) {
            val start = input.selectionStart
            val end = input.selectionEnd
            input.transformationMethod = if (hidden) PasswordTransformationMethod.getInstance() else null
            if (start >= 0 && end >= 0) input.setSelection(start,end)
            reveal.bind(if (hidden) "visibility" else "visibility_off",feed.accent)
            reveal.action(if (hidden) R.string.backup_show_password else R.string.backup_hide_password) {
                if (input.isEnabled) mask(!hidden)
            }
        }
    }
}
