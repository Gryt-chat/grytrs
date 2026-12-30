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

    @Test
    fun onlyPinsAndSettingsStayWhereBackupsLook() {
        val base = Files.createTempDirectory("keys").toFile()
        val dir = File(base, "files")
        val kept = File(base, "no_backup")
        File(dir, "mls").mkdirs()
        val pins = fileName("server-pins".toByteArray())
        val account = fileName("account".toByteArray())
        for (name in listOf(pins, "$pins.bak", "profile", account, "mls/a.state", "push")) File(dir, name).writeText(name)
        kept.mkdirs()
        File(kept, account).writeText("newer")

        keepOutOfBackup(dir, kept)
        assertEquals(setOf(pins, "$pins.bak", "profile"), dir.walk().filter { it.isFile }.map { it.name }.toSet())
        assertEquals("newer", File(kept, account).readText())
        assertEquals("push", File(kept, "push").readText())
        assertEquals("mls/a.state", File(kept, "mls/a.state").readText())
        base.deleteRecursively()
    }
}
