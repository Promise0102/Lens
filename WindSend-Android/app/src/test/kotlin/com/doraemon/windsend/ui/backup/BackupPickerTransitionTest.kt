package com.doraemon.windsend.ui.backup

import com.doraemon.windsend.R
import com.doraemon.windsend.backup.BackupDeviceStore
import com.doraemon.windsend.backup.BackupDocumentStore
import com.doraemon.windsend.backup.BackupService
import com.doraemon.windsend.backup.BackupSettingsStore
import com.doraemon.windsend.data.DeviceRestoreBase
import com.doraemon.windsend.diagnostics.DiagnosticRecorder
import com.doraemon.windsend.protocol.device.DeviceProfile
import com.doraemon.windsend.runtime.AppUiSettings
import com.doraemon.windsend.runtime.PortableSettings
import java.io.ByteArrayOutputStream
import kotlin.coroutines.CoroutineContext
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import org.junit.Test

class BackupPickerTransitionTest {
    private val work = ArrayDeque<Runnable>()
    private val queued = object : CoroutineDispatcher() {
        override fun dispatch(context: CoroutineContext, block: Runnable) {
            work.addLast(block)
        }
    }

    private fun drain() {
        while (work.isNotEmpty()) work.removeFirst().run()
    }

    private val deleted = mutableListOf<String>()
    private val written = mutableListOf<String>()
    private val output = ByteArrayOutputStream()
    private val service = BackupService(
        documents = object : BackupDocumentStore {
            override fun openInput(uri: String) = error("Unexpected import")
            override fun openOutput(uri: String) = output.also { written.add(uri) }
            override fun deleteBestEffort(uri: String) {
                deleted.add(uri)
            }
        },
        devices = object : BackupDeviceStore {
            override suspend fun awaitReadyDevices() = error("Settings only")
            override suspend fun restore(base: DeviceRestoreBase, devices: List<DeviceProfile>) = error("Unexpected restore")
        },
        preferences = object : BackupSettingsStore {
            override suspend fun awaitCurrentSettings() = AppUiSettings(defaultLocalDeviceName = "Fixture")
            override suspend fun restore(snapshot: PortableSettings) = error("Unexpected restore")
        },
        onDevicesRestored = { _, _ -> error("Unexpected restore") },
        cryptoDispatcher = Dispatchers.Unconfined,
        appVersion = "fixture",
        nowMillis = { 1L },
    )

    private fun session() = BackupSession(service, DiagnosticRecorder(), Dispatchers.Unconfined, queued).also {
        it.updateEncrypt(false)
    }

    @Test
    fun oldPickerReturningAfterNewPreparationCannotConsumeTheCurrentBuffer() {
        val session = session()
        fun prepare(): BackupStep.Save {
            session.prepare(false)
            drain()
            val step = session.step as BackupStep.Save
            check(session.consumeSavePickerLaunch(step))
            return step
        }
        val first = prepare()
        session.cancelSave()
        val second = prepare()
        session.cancelSave()
        val current = prepare()
        val expected = current.bytes.copyOf()
        session.save("content://fixture/old", first.pickerKey)
        session.save(null, second.pickerKey)
        drain()
        check(session.step === current && session.isAwaitingSavePicker)
        check(session.error == null && written.isEmpty() && deleted.isEmpty())
        check(current.bytes.contentEquals(expected))
        session.save("content://fixture/new", current.pickerKey)
        drain()
        check(written == listOf("content://fixture/new") && output.toByteArray().contentEquals(expected))
        check(current.bytes.all { it == 0.toByte() })
        // Simulate duplicate delivery and process restoration with the very same URI.
        session.save("content://fixture/new", first.pickerKey)
        drain()
        session.close()
        val restarted = session()
        restarted.save("content://fixture/new", current.pickerKey)
        drain()
        check(restarted.error?.messageRes == R.string.backup_export_interrupted)
        check(deleted.isEmpty() && written.size == 1 && output.toByteArray().contentEquals(expected))
        restarted.close()
    }

    @Test
    fun multipleCancelledPickersConsumeOnlyTheirOutstandingResults() {
        val session = session()
        repeat(2) {
            session.prepare(false)
            drain()
            val save = session.step as BackupStep.Save
            check(session.consumeSavePickerLaunch(save))
            check(!session.consumeSavePickerLaunch(save))
            if (it == 0) session.cancelSave() else session.setRouteForeground(false)
            check(save.bytes.all { byte -> byte == 0.toByte() })
            session.setRouteForeground(true)
        }
        session.save(null)
        session.save("content://fixture/late")
        drain()
        check(session.error == null && deleted == listOf("content://fixture/late"))
        session.save("content://fixture/interrupted")
        drain()
        check(session.error?.messageRes == R.string.backup_export_interrupted)
        check(deleted.last() == "content://fixture/interrupted")
        check(output.size() == 0)
        session.close()
    }

    @Test
    fun coverDuringPrepareDropsBufferButCoverDuringWriteKeepsItsOwner() {
        val session = session()
        session.prepare(false)
        session.setRouteForeground(false)
        drain()
        check(session.step == BackupStep.Start && !session.isAwaitingSavePicker)
        session.setRouteForeground(true)
        session.prepare(false)
        drain()
        val save = session.step as BackupStep.Save
        check(session.consumeSavePickerLaunch(save))
        session.save("content://fixture/write")
        check(session.isWorking)
        session.setRouteForeground(false)
        session.cancelSave()
        session.save(null)
        drain()
        check(output.size() > 0 && deleted.isEmpty())
        check(save.bytes.all { it == 0.toByte() })
        check(session.notice == BackupNotice.Exported)
        session.close()
    }
}
