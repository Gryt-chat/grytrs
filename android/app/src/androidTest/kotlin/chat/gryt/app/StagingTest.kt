package chat.gryt.app

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import org.junit.Assert.assertEquals
import org.junit.Test

class StagingTest {
    @Test
    fun aPictureGivesItsColoursRowByRow() {
        val colours = listOf(Color.RED, Color.GREEN, Color.BLUE, Color.TRANSPARENT, Color.BLACK, Color.YELLOW)
        val picture = Bitmap.createBitmap(91, 60, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(picture)
        colours.forEachIndexed { i, c -> canvas.drawRect(i % 3 * 30f, i / 3 * 30f, i % 3 * 30f + 31, i / 3 * 30f + 30, Paint().apply { color = c }) }
        val out = sixColours(picture)
        assertEquals(listOf("#ff0000", "#00ff00", "#0000ff", "null", "#000000", "#ffff00"), (0 until 6).map { out.get(it).toString() })
    }
}
