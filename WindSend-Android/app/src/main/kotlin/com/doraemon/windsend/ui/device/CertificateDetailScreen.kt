package com.doraemon.windsend.ui.device

import android.content.Context
import android.content.res.Resources
import android.graphics.Canvas
import android.graphics.Typeface
import android.text.InputType
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.inputmethod.EditorInfo
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.compose.material3.ColorScheme
import androidx.core.widget.doAfterTextChanged
import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.bit
import com.doraemon.windsend.R
import com.doraemon.windsend.protocol.device.DeviceProfile
import com.doraemon.windsend.protocol.tls.CertificateInspector
import com.doraemon.windsend.protocol.tls.CertificateSummary
import com.doraemon.windsend.protocol.tls.SniSelector
import com.doraemon.windsend.protocol.tls.TlsServerIdentity
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter

private data class ParsedCertView(
    val summary: CertificateSummary,
    val identity: TlsServerIdentity,
)

private sealed interface CertParseOutcome {
    data object Empty : CertParseOutcome
    data class Parsed(val view: ParsedCertView) : CertParseOutcome
    data class Error(val message: String) : CertParseOutcome
}

private fun parseCertificatePem(rawPem: String): CertParseOutcome {
    val trimmed = rawPem.trim()
    if (trimmed.isEmpty()) return CertParseOutcome.Empty
    return runCatching {
        val cert = CertificateInspector.parsePemCertificates(trimmed).first()
        CertParseOutcome.Parsed(
            ParsedCertView(
                summary = CertificateInspector.inspect(cert),
                identity = SniSelector.selectIdentity(cert),
            ),
        )
    }.getOrElse { err ->
        CertParseOutcome.Error(err.message ?: err::class.java.simpleName)
    }
}

internal class CertificateDetailScreen(context: Context, res: Resources, colors: ColorScheme) :
    DevicePage(context, res, colors, R.string.cert_detail_title) {
    private val body = LinearLayout(context).apply { orientation = VERTICAL }
    private val scroll = ScrollView(context)
    private var peer: DeviceProfile? = null
    private var save: (DeviceProfile, String) -> Unit = { _, _ -> }
    private var outcome: CertParseOutcome = CertParseOutcome.Empty
    private var editor: EditText? = null
    private var refreshPending = false

    init {
        scroll.id = android.R.id.custom
        scroll.addView(body, LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT)
        addView(scroll, LayoutParams(LayoutParams.MATCH_PARENT, 0, 1f))
    }

    fun bind(device: DeviceProfile?, visible: Boolean, onBack: () -> Unit,
        onSaveCertificate: (DeviceProfile, String) -> Unit) {
        bindOwner(visible, onBack)
        save = onSaveCertificate
        val changed = body.childCount == 0 || device?.id != peer?.id
        peer = device
        if (!changed) return
        editor = null
        body.removeAllViews()
        outcome = device?.let { parseCertificatePem(it.trustedCertificatePem) } ?: CertParseOutcome.Empty
        render()
    }

    override fun confirm() = inspect(true)

    private fun inspect(submit: Boolean) {
        if (!current || peer == null) return
        outcome = parseCertificatePem(editor?.text?.toString().orEmpty())
        render(submit)
    }

    private fun render(submit: Boolean = false) {
        val parsed = (outcome as? CertParseOutcome.Parsed)?.view
        val summary = parsed?.summary
        val names = summary?.let { it.dnsSans + it.ipSans }.orEmpty()
        val selected = parsed?.identity?.sniHostName
        val state = when {
            peer == null -> -1
            parsed != null -> 2
            outcome is CertParseOutcome.Error -> 1
            else -> 0
        }
        val now = System.currentTimeMillis()
        val tree = RustUi.page(64, intArrayOf(state, submit.bit(),
            summary?.let { now.compareTo(it.notBeforeEpochMs) } ?: 0,
            summary?.let { now.compareTo(it.notAfterEpochMs) } ?: 0,
            names.size, (selected != null).bit()))
        if (tree[6] != 0) {
            save(checkNotNull(peer), checkNotNull(editor).text.toString().trim())
            finishPage()
            return
        }
        // Keep focus, selection, composing span and undo history during edits.
        // Only the first edit after a parse needs to invalidate metadata.
        val keep = if (editor != null) 2 else 0
        if (body.childCount > keep) body.removeViews(keep, body.childCount - keep)
        if (keep == 0) {
            chrome(tree)
            val pad = px(tree[4])
            body.setPadding(pad, pad, pad, pad)
        }
        val labels = intArrayOf(R.string.cert_detail_validity, R.string.cert_detail_subject,
            R.string.cert_detail_issuer, R.string.cert_detail_serial, R.string.cert_detail_fingerprint,
            R.string.cert_detail_domains, R.string.cert_detail_domains)
        fun value(slot: Int): String {
            val info = checkNotNull(summary)
            return when (slot) {
                0 -> {
                    val status = res.getString(when (tree[7]) {
                        1 -> R.string.cert_detail_status_not_yet
                        2 -> R.string.cert_detail_status_expired
                        else -> R.string.cert_detail_status_valid
                    })
                    formatCertEpoch(info.notBeforeEpochMs) + " – " + formatCertEpoch(info.notAfterEpochMs) + " (" + status + ")"
                }
                1 -> info.subjectDn.ifBlank { "-" }
                2 -> info.issuerDn.ifBlank { "-" }
                3 -> info.serialHex
                4 -> info.sha256Fingerprint
                6 -> res.getString(R.string.cert_detail_no_domains)
                else -> res.getString(R.string.cert_detail_sni_selected, checkNotNull(selected))
            }
        }
        for (i in 10 + keep * 5 until tree.size step 5) {
            val role = tree[i]
            val slot = tree[i + 1]
            val size = tree[i + 2].toFloat()
            val x = px(tree[i + 3])
            val y = px(tree[i + 4])
            val child = when (role) {
                0 -> label(res.getString(R.string.device_settings_missing), muted)
                1 -> LinearLayout(context).apply {
                    gravity = Gravity.CENTER_VERTICAL
                    addView(label(res.getString(R.string.cert_detail_pem_title), ink, heading = true)
                        .apply { textSize = size }, LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f))
                    addView(Icon("refresh", R.string.cert_detail_parse).apply {
                        setOnClickListener { inspect(false) }
                    }, px(tree[1]), px(tree[1]))
                }
                2 -> newEditor(checkNotNull(peer).trustedCertificatePem, tree[8], tree[9]).also { editor = it }
                3 -> {
                    val message = if (slot != 0) res.getString(R.string.cert_detail_empty_error)
                        else (outcome as CertParseOutcome.Error).message
                    label(res.getString(R.string.cert_detail_parse_error) + ": " + message, errorTint).apply {
                        accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
                    }
                }
                4 -> label(res.getString(R.string.cert_detail_info_title), ink, heading = true)
                5 -> View(context).apply { setBackgroundColor(edge) }
                6 -> label(res.getString(labels[slot]), accent)
                7 -> label(value(slot), ink)
                8 -> label(value(slot), ink).apply { typeface = Typeface.MONOSPACE }
                9 -> label(names.joinToString("\n") {
                    if (it.equals(selected, ignoreCase = true)) "★ $it" else it
                }, ink)
                10 -> label(value(slot), muted)
                else -> error("Invalid certificate node")
            }
            if (child is TextView) {
                child.textSize = size
                if (role == 4 || role >= 6) child.setTextIsSelectable(true)
            }
            child.setPadding(x, y, x, y)
            body.addView(child, LayoutParams.MATCH_PARENT, if (role == 5) 1 else LayoutParams.WRAP_CONTENT)
        }
        refreshPending = state > 0 || submit
    }

    private fun newEditor(initial: String, min: Int, max: Int) = object : EditText(context) {
        init {
            isSaveEnabled = false
            importantForAutofill = IMPORTANT_FOR_AUTOFILL_NO
            background = null
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE or
                InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
            imeOptions = EditorInfo.IME_FLAG_NO_EXTRACT_UI or EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING
            typeface = Typeface.MONOSPACE
            minLines = min
            maxLines = max
            gravity = Gravity.START or Gravity.TOP
            contentDescription = res.getString(R.string.cert_detail_pem_title)
            setTextColor(ink)
            setText(initial)
            doAfterTextChanged {
                if (refreshPending && this === editor) {
                    outcome = CertParseOutcome.Empty
                    render()
                }
            }
        }
        override fun onTouchEvent(event: MotionEvent): Boolean {
            if (event.actionMasked == MotionEvent.ACTION_DOWN && (canScrollVertically(-1) || canScrollVertically(1)))
                parent?.requestDisallowInterceptTouchEvent(true)
            return super.onTouchEvent(event)
        }
        override fun onDraw(canvas: Canvas) {
            val checkpoint = canvas.save()
            canvas.translate(scrollX.toFloat(), scrollY.toFloat())
            painter.draw(canvas, this, if (isFocused) accent else edge, 7, paper, accent, if (isFocused) 1f else 0f)
            canvas.restoreToCount(checkpoint)
            super.onDraw(canvas)
        }
    }
}

private val CERT_DATE_FORMATTER: DateTimeFormatter =
    DateTimeFormatter.ofPattern("yyyy-MM-dd HH:mm").withZone(ZoneId.systemDefault())

private fun formatCertEpoch(epochMs: Long): String {
    return CERT_DATE_FORMATTER.format(Instant.ofEpochMilli(epochMs))
}
