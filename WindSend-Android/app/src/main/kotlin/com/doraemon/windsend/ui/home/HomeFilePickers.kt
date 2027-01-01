package com.doraemon.windsend.ui.home

import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.result.ActivityResultLauncher
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContract
import androidx.activity.result.contract.ActivityResultContracts
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner
import com.doraemon.windsend.platform.AppLocaleManager
import com.doraemon.windsend.platform.HomePickerRoute
import com.doraemon.windsend.platform.PickerAction
import com.doraemon.windsend.platform.PickerCall
import com.doraemon.windsend.platform.PickerContract
import com.doraemon.windsend.recordPickerDiagnostic
import com.doraemon.windsend.runtime.AppGraph
import com.doraemon.windsend.R
import com.doraemon.windsend.diagnostics.DiagnosticLevel
import com.doraemon.windsend.diagnostics.DiagnosticOperationContext
import com.doraemon.windsend.diagnostics.RequestTiming
import com.doraemon.windsend.platform.ContentPickerRequest
import com.doraemon.windsend.platform.FilePickerAttemptOutcome
import com.doraemon.windsend.platform.FilePickerIntentFactory
import com.doraemon.windsend.platform.FilePickerLaunchCoordinator
import com.doraemon.windsend.platform.FilePickerPreference
import com.doraemon.windsend.platform.GuardedPickerAttemptOutcome
import com.doraemon.windsend.platform.OpenContentDocumentsContract
import com.doraemon.windsend.platform.PickerDiagnosticEvent
import com.doraemon.windsend.ui.feedback.ActionFeedback

// Save the original recipient and correlation data only, never a URI or payload.
private data class PendingPicker(
    val deviceId: String, val opId: String, val kind: String, val startedNanos: Long,
)

/** Registered at the Activity, independent of navigation, composition and
 * animation. Rust owns attempt ids, fallback order and single-use delivery. */
internal class HomeFilePickers(
    private val activity: ComponentActivity,
    private val graph: AppGraph,
    private val onFeedback: (ActionFeedback) -> Unit,
) : DefaultLifecycleObserver {
    private val saved = activity.savedStateRegistry.consumeRestoredStateForKey(SAVED_KEY)
    private val route = HomePickerRoute(saved?.getIntArray("route"))
    private var owner = saved?.let {
        PendingPicker(it.getString("device") ?: return@let null, it.getString("op") ?: return@let null,
            it.getString("kind") ?: return@let null, it.getLong("start"))
    }
    private var launcher: ActivityResultLauncher<*>? = null
    private var disposed = false

    init {
        activity.lifecycle.addObserver(this)
        activity.savedStateRegistry.registerSavedStateProvider(SAVED_KEY) {
            Bundle().apply {
                putIntArray("route", route.snapshot())
                owner?.let {
                    putString("device", it.deviceId)
                    putString("op", it.opId)
                    putString("kind", it.kind)
                    putLong("start", it.startedNanos)
                }
            }
        }
        val restored = route.resume(owner != null)
        if (restored != null) register(restored, launch = false) else owner = null
    }

    override fun onDestroy(owner: LifecycleOwner) {
        disposed = true
        launcher?.unregister()
        launcher = null
        this.owner = null
    }

    private fun register(call: PickerCall, launch: Boolean = true, packageName: String? = null) {
        fun <I, O> attach(contract: ActivityResultContract<I, O>, argument: I, values: (O) -> List<Uri>) {
            val active = activity.activityResultRegistry.register(call.key, contract) { result ->
                consume(call.id, values(result))
            }
            // Registering a restored key may dispatch synchronously.
            if (owner == null || disposed) {
                active.unregister()
                return
            }
            launcher = active
            if (launch) try {
                active.launch(argument)
            } catch (error: Exception) {
                active.unregister()
                launcher = null
                throw error
            }
        }
        when (call.contract) {
            PickerContract.Document -> attach(ActivityResultContracts.OpenMultipleDocuments(), arrayOf("*/*")) { it }
            PickerContract.Content -> attach(OpenContentDocumentsContract(), ContentPickerRequest()) { it }
            PickerContract.Custom -> attach(OpenContentDocumentsContract(), ContentPickerRequest(packageName)) { it }
            PickerContract.Photos -> attach(ActivityResultContracts.PickMultipleVisualMedia(),
                PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageAndVideo)) { it }
            PickerContract.MediaContent -> attach(OpenContentDocumentsContract(),
                ContentPickerRequest(mimeTypes = FilePickerIntentFactory.VISUAL_MEDIA_MIME_TYPES)) { it }
            PickerContract.Tree -> attach(ActivityResultContracts.OpenDocumentTree(), null) { listOfNotNull(it) }
        }
    }

    private fun consume(id: Int, values: List<Uri>) {
        if (disposed) return
        val request = owner ?: return
        val action = route.result(id, values.isNotEmpty())
        if (action == PickerAction.Ignore) return
        owner = null
        val registered = launcher
        launcher = null
        // ActivityResultRegistry removes the launched key after the callback.
        // Unregister that exact launcher only after dispatch has returned.
        if (registered != null) activity.window.decorView.post { registered.unregister() }
        val timing = RequestTiming(request.kind, request.startedNanos, System.nanoTime())
        val operation = DiagnosticOperationContext(request.opId, timing)
        val result = if (action == PickerAction.Cancel) "cancelled" else "selected"
        report(request, result, mapOf("count" to values.size.toString()))
        when (action) {
            PickerAction.Files -> graph.startFileUpload(deviceId = request.deviceId, uris = values, operation = operation)
            PickerAction.Folder -> graph.startFolderUpload(deviceId = request.deviceId, treeUri = values.single(), operation = operation)
            else -> Unit
        }
    }

    private fun report(request: PendingPicker, suffix: String, fields: Map<String, String> = emptyMap(),
        level: DiagnosticLevel = DiagnosticLevel.INFO, error: Throwable? = null) {
        recordPickerDiagnostic(graph, PickerDiagnosticEvent(level, "ui." + request.kind + "." + suffix,
            request.opId, request.deviceId, error?.let(FilePickerLaunchCoordinator::classifyLaunchError), fields))
    }

    private fun begin(deviceId: String, kind: String): PendingPicker? {
        if (disposed || owner != null) return null
        val request = PendingPicker(deviceId, graph.diagnostics.nextOperationId(), kind, System.nanoTime())
        owner = request
        report(request, "open")
        return request
    }

    private fun failed(request: PendingPicker, failure: Throwable, message: Int,
        extra: Map<String, String>, packageName: String? = null) {
        if (request !== owner) return
        owner = null
        report(request, "launch_failed", extra + mapOf(
            "errorType" to failure::class.java.simpleName, "errorMessage" to (failure.message ?: "no message")
        ), DiagnosticLevel.ERROR, failure)
        val resources = if (Build.VERSION.SDK_INT >= 33) activity.resources else activity.createConfigurationContext(
            AppLocaleManager.localizedConfiguration(activity.resources.configuration, graph.settings.value.appLanguage),
        ).resources
        val text = if (packageName == null) resources.getString(message) else resources.getString(message, packageName)
        onFeedback(ActionFeedback(id = 0L, message = text, isError = true, diagnosticOpId = request.opId))
    }

    fun pickFiles(deviceId: String, preference: FilePickerPreference) {
        val request = begin(deviceId, "file_picker") ?: return
        val packageName = (preference as? FilePickerPreference.CustomApp)?.packageName
        val outcome = FilePickerLaunchCoordinator.launchFilePicker(preference, route) { register(it, packageName = packageName) }
        when (outcome) {
            is FilePickerAttemptOutcome.Launched -> if (outcome.fallbackFrom != null) report(request, "fallback", mapOf(
                "configuredMode" to preference.wireMode, "fallbackMode" to outcome.modeUsed.wireMode,
                "errorType" to (outcome.fallbackError?.let { it::class.java.simpleName } ?: "unknown"),
            ), DiagnosticLevel.WARN)
            is FilePickerAttemptOutcome.Failed -> failed(request, outcome.error,
                if (packageName == null) R.string.err_file_picker_unavailable else R.string.err_custom_file_picker_unavailable,
                buildMap {
                    put("configuredMode", preference.wireMode)
                    put("fallbackAttempted", outcome.fallbackAttempted.toString())
                    if (packageName != null) put("targetPackage", packageName)
                }, packageName)
        }
    }

    fun pickVisualMedia(deviceId: String) {
        val request = begin(deviceId, "media_picker") ?: return
        when (val result = route.launch(PickerContract.Photos) { register(it) }) {
            is GuardedPickerAttemptOutcome.Launched -> if (result.usedFallback) report(request, "fallback", mapOf(
                "fallbackAction" to Intent.ACTION_GET_CONTENT,
                "errorType" to (result.fallbackError?.let { it::class.java.simpleName } ?: "unknown"),
            ), DiagnosticLevel.WARN)
            is GuardedPickerAttemptOutcome.Failed -> failed(request, result.error, R.string.err_media_picker_unavailable,
                mapOf("fallbackAttempted" to result.fallbackAttempted.toString()))
        }
    }

    fun pickFolder(deviceId: String) {
        val request = begin(deviceId, "folder_picker") ?: return
        val result = route.launch(PickerContract.Tree) { register(it) }
        if (result is GuardedPickerAttemptOutcome.Failed) failed(request, result.error, R.string.err_folder_picker_unavailable,
            mapOf("purpose" to "upload_folder", "action" to Intent.ACTION_OPEN_DOCUMENT_TREE))
    }

    private companion object {
        const val SAVED_KEY = "windsend.home.picker"
    }
}
