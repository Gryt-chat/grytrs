package chat.gryt.app

import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import org.junit.Assert.*
import org.junit.Test

class FormattingTest {
    @Test fun wrappingRespectsSurrogatesAndComposition() {
        val value = TextFieldValue("a\uD83D\uDE03b", TextRange(1, 3))
        val bold = formatted(value, "Bold")
        assertEquals(TextRange(3, 5), bold.selection)
        assertEquals(value, formatted(bold, "Bold"))
        val broken = value.copy(selection = TextRange(1, 2))
        assertEquals(broken, formatted(broken, "Bold"))
        val ime = value.copy(composition = TextRange(1, 3))
        assertEquals(ime, formatted(ime, "Code"))
    }

    @Test fun headingsReplaceAndToggleAcrossLines() {
        val value = TextFieldValue("# one\n\ntwo", TextRange(2, 10))
        val heading = formatted(value, "H2")
        assertEquals("## one\n\n## two", heading.text)
        assertEquals("one\n\ntwo", formatted(heading, "H2").text)
        assertEquals(TextRange(6), formatted(TextFieldValue("abc", TextRange(0, 3)), "Link").selection)
    }
}
