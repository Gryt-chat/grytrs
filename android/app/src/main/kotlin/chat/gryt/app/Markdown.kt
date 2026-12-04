package chat.gryt.app

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.withLink
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp

@Composable
fun MessageText(message: ChatMessage, size: TextUnit, lineHeight: TextUnit, modifier: Modifier = Modifier, align: TextAlign = TextAlign.Start, onChannel: (String) -> Unit = {}) {
    val c = colors
    val blocks = message.blocks
    when {
        message.sealedNote != null -> Txt(AnnotatedString(message.sealedNote, SpanStyle(fontStyle = FontStyle.Italic)), c.muted, size, modifier, lineHeight = lineHeight, align = align)
        blocks == null -> Txt(message.text, c.text, size, modifier, lineHeight = lineHeight, align = align)
        else -> Column(modifier) {
            for (block in blocks) Box(Modifier.padding(top = (block.top * size.value).dp)) { MdRow(block, size, lineHeight, onChannel) }
        }
    }
}

@Composable
private fun MdRow(block: MdBlock, size: TextUnit, lineHeight: TextUnit, onChannel: (String) -> Unit) {
    val c = colors
    val shape = RoundedCornerShape(Radius.md)
    when (block.kind) {
        "rule" -> Box(Modifier.fillMaxWidth().height(1.dp).background(c.border))
        "code" -> Txt(
            AnnotatedString(block.runs.firstOrNull()?.text.orEmpty(), SpanStyle(fontFamily = FontFamily.Monospace)), c.text, (size.value - 2).sp,
            Modifier.fillMaxWidth().background(c.surface, shape).border(1.dp, c.border, shape).padding(horizontal = 12.dp, vertical = 8.dp),
            lineHeight = (size.value + 2).sp,
        )
        "quote" -> Row(Modifier.height(IntrinsicSize.Min), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Box(Modifier.width(3.dp).fillMaxHeight().background(c.muted, RoundedCornerShape(2.dp)))
            Txt(styled(block.runs, c, onChannel), c.muted, size, lineHeight = lineHeight)
        }
        "bullet" -> Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Txt("•", c.text, size, lineHeight = lineHeight)
            Txt(styled(block.runs, c, onChannel), c.text, size, lineHeight = lineHeight)
        }
        "h1", "h2", "h3" -> {
            val scale = when (block.kind) { "h1" -> 1.35f; "h2" -> 1.2f; else -> 1.08f }
            Txt(styled(block.runs, c, onChannel), c.text, size * scale, weight = FontWeight.W700, lineHeight = 1.3.em)
        }
        else -> Txt(styled(block.runs, c, onChannel), c.text, size, lineHeight = lineHeight)
    }
}

// A mention of you gets a tint behind it, like the phone app; an unknown channel reads as private.
fun styled(runs: List<Span>, c: GrytColors, onChannel: (String) -> Unit = {}) = buildAnnotatedString {
    for (s in runs) {
        val marks = SpanStyle(
            fontWeight = if (s.bold) FontWeight.W700 else null,
            fontStyle = if (s.italic) FontStyle.Italic else null,
            textDecoration = if (s.strike) TextDecoration.LineThrough else null,
            fontFamily = if (s.code) FontFamily.Monospace else null,
            background = if (s.code) c.surfaceHover else Color.Unspecified,
        )
        val tint = s.color?.let(::parseHex) ?: c.accent
        val token = when (s.style) {
            "hit" -> SpanStyle(color = tint, fontWeight = FontWeight.W800, background = c.surfaceHover)
            "token", "channel" -> SpanStyle(color = tint, fontWeight = FontWeight.W600)
            "private" -> SpanStyle(color = c.muted, fontWeight = FontWeight.W600)
            else -> null
        }
        withStyle(marks) {
            val href = s.href
            if (s.style == "link" && href != null) {
                withLink(LinkAnnotation.Url(href, TextLinkStyles(SpanStyle(color = c.accent, textDecoration = TextDecoration.Underline)))) { append(s.text) }
            } else if (s.style == "channel" && s.channel != null) {
                withLink(LinkAnnotation.Clickable("channel", TextLinkStyles(token)) { onChannel(s.channel) }) { append(s.text) }
            } else if (token != null) withStyle(token) { append(s.text) } else append(s.text)
        }
    }
}
