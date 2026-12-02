package chat.gryt.app

import android.content.Intent
import android.graphics.BitmapFactory
import android.os.SystemClock
import android.view.accessibility.AccessibilityNodeInfo
import androidx.test.platform.app.InstrumentationRegistry
import chat.gryt.core.GrytSession
import com.google.mlkit.vision.common.InputImage
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test

class ScanTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val app = instrumentation.targetContext

    @Test
    fun aLinkQrDecodesToTextCoreTakes(): Unit = runBlocking {
        val png = instrumentation.context.assets.open("link-qr.png").use(BitmapFactory::decodeStream)
        val read = CompletableDeferred<String>()
        val reader = QrReader { read.complete(it) }
        reader.read(InputImage.fromBitmap(png, 0))
        val text = withTimeout(10_000) { read.await() }
        reader.close()
        assertEquals(LINK_QR, text)
        GrytSession().use { s ->
            s.send(JSONObject(mapOf("type" to "scan", "text" to text)))
            assertTrue(withTimeout(5_000) { s.events.first() }.getBoolean("ok"))
        }
    }

    @Test
    fun aRefusedCameraPointsToSettingsAndKeepsTyping() {
        assumeTrue("camera already granted, and revoking it kills this process", app.checkSelfPermission(android.Manifest.permission.CAMERA) != android.content.pm.PackageManager.PERMISSION_GRANTED)
        shell("pm set-permission-flags ${app.packageName} android.permission.CAMERA user-fixed")
        try {
            val open = Intent(app, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK)
                .putExtra("GRYT_DEV_NICKNAME", "Juno").putExtra("devOpen", "you")
            instrumentation.startActivitySync(open)
            if (find("Get started", 10_000) != null) tap("Get started")
            tap("Link a device")
            tap("Scan the code")
            assertNotNull("no way to Settings", find("Open Settings"))
            assertNotNull("typing went away", find("Code"))
        } finally {
            shell("pm clear-permission-flags ${app.packageName} android.permission.CAMERA user-fixed")
        }
    }

    private fun shell(command: String) {
        instrumentation.uiAutomation.executeShellCommand(command).use { fd -> android.os.ParcelFileDescriptor.AutoCloseInputStream(fd).readBytes() }
    }

    private fun nodes(): List<AccessibilityNodeInfo> {
        val out = mutableListOf<AccessibilityNodeInfo>()
        fun walk(n: AccessibilityNodeInfo?) {
            n ?: return
            out += n
            for (i in 0 until n.childCount) walk(n.getChild(i))
        }
        walk(instrumentation.uiAutomation.rootInActiveWindow)
        return out
    }

    private fun label(n: AccessibilityNodeInfo) = (n.text ?: n.contentDescription)?.toString()

    private fun find(label: String, wait: Long = 8_000): AccessibilityNodeInfo? {
        val end = SystemClock.uptimeMillis() + wait
        while (SystemClock.uptimeMillis() < end) {
            nodes().firstOrNull { label(it) == label }?.let { return it }
            SystemClock.sleep(200)
        }
        return null
    }

    private fun tap(label: String) {
        var node = find(label) ?: throw AssertionError("no $label on screen: ${nodes().mapNotNull(::label)}")
        while (!node.isClickable) node = node.parent ?: break
        node.performAction(AccessibilityNodeInfo.ACTION_CLICK)
        instrumentation.waitForIdleSync()
    }

    private companion object {
        const val LINK_QR = "*GRYT*1*QJ0KMSXXFMARMHZY9RS05DPF3R*YKJAGB8C0TB3HP97TCGC8EVG2RGANRX1MEJFQ0H5NJQMFG0A6G3G"
    }
}
