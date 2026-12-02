package chat.gryt.app

import android.content.Intent
import android.os.SystemClock
import android.view.accessibility.AccessibilityNodeInfo
import androidx.test.platform.app.InstrumentationRegistry
import chat.gryt.core.DeviceStorage
import chat.gryt.core.GrytSession
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test

class LinkWarnTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val app = instrumentation.targetContext

    @Test
    fun aPhoneWithASeedIsWarnedBeforeItLinks(): Unit = runBlocking {
        GrytSession(storage = DeviceStorage(app)).use { s ->
            s.send(JSONObject(mapOf("type" to "seed_words")))
            assertEquals("seed_words", withTimeout(5_000) { s.events.first() }.getString("type"))
        }
        val relay = InstrumentationRegistry.getArguments().getString("relay") ?: "http://10.0.2.2:8799"
        val open = Intent(app, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK)
            .putExtra("GRYT_DEV_NICKNAME", "Juno").putExtra("GRYT_DEV_RELAY", relay).putExtra("devOpen", "you")
        instrumentation.startActivitySync(open)
        if (find("Get started", 10_000) != null) tap("Get started")
        tap("Link this device")
        assertNotNull("no warning", find("Link anyway"))
        assertNull("the code showed before Link anyway", find("Linking code ", 1_000, prefix = true))
        tap("Link anyway")
        assertNotNull("no code after Link anyway", find("Linking code ", 15_000, prefix = true))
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

    private fun find(label: String, wait: Long = 8_000, prefix: Boolean = false): AccessibilityNodeInfo? {
        val end = SystemClock.uptimeMillis() + wait
        while (SystemClock.uptimeMillis() < end) {
            nodes().firstOrNull { n -> label(n)?.let { if (prefix) it.startsWith(label) else it == label } == true }?.let { return it }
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
}
