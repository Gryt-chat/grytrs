package chat.gryt.core

import java.io.File
import java.nio.file.Files
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class DeviceStorageKeysTest {
    @Test
    fun noKeyNamesAFileOutsideTheDirectory() {
        val base = Files.createTempDirectory("keys").toFile()
        val dir = File(base, "rust-core").apply { mkdirs() }
        File(base, "secret").writeText("outside")
        File(dir, "mls").mkdirs()
        File(dir, "mls/a.state").writeText("old")

        val name = fileName("../secret".toByteArray())
        assertEquals(64, name.length)
        assertEquals(dir.canonicalFile, File(dir, name).canonicalFile.parentFile)
        assertNull(legacyFile(dir, "../secret".toByteArray()))
        assertNull(legacyFile(dir, "/../../secret".toByteArray()))
        assertNull(legacyFile(dir, "mls".toByteArray()))
        assertEquals(File(dir, "mls/a.state").canonicalFile, legacyFile(dir, "mls/a.state".toByteArray()))
        val hashed = fileName("profile".toByteArray())
        File(dir, hashed).writeText("someone else's")
        File(dir, "$hashed.bak").writeText("someone else's")
        assertNull(legacyFile(dir, hashed.toByteArray()))
        assertNull(legacyFile(dir, "./$hashed".toByteArray()))
        assertNull(legacyFile(dir, "$hashed.bak".toByteArray()))
        base.deleteRecursively()
    }
}
