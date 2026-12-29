package chat.gryt.app

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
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
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.withLink
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp

@Composable
fun MessageText(message: ChatMessage, size: TextUnit, lineHeight: TextUnit, modifier: Modifier = Modifier, align: TextAlign = TextAlign.Start, links: ChannelLinks? = null, headings: Float = 1f) {
    val c = colors
    val blocks = message.blocks
    when {
        message.sealedNote != null -> Txt(AnnotatedString(message.sealedNote, SpanStyle(fontStyle = FontStyle.Italic)), c.muted, size, modifier, lineHeight = lineHeight, align = align)
        blocks == null -> Txt(message.text, c.text, size, modifier, lineHeight = lineHeight, align = align)
        else -> Column(modifier) {
            for (block in blocks) Box(Modifier.padding(top = (block.top * size.value).dp)) { MdRow(block, size, lineHeight, links, headings) }
        }
    }
}

@Composable
private fun MdRow(block: MdBlock, size: TextUnit, lineHeight: TextUnit, links: ChannelLinks?, headings: Float) {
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
            Txt(styled(block.runs, c, links), c.muted, size, lineHeight = lineHeight)
        }
        "bullet" -> Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Txt("•", c.text, size, lineHeight = lineHeight)
            Txt(styled(block.runs, c, links), c.text, size, lineHeight = lineHeight)
        }
        "emoji" -> Txt(styled(block.runs, c, links), c.text, (52 / 1.2f).sp, lineHeight = 1.25.em)
        "h1", "h2", "h3" -> {
            val scale = when (block.kind) { "h1" -> 1.35f; "h2" -> 1.2f; else -> 1.08f }
            Txt(styled(block.runs, c, links), c.text, size * scale * headings, weight = FontWeight.W700, lineHeight = 1.3.em)
        }
        "table" -> MdTable(block.rows, size * 0.9f, lineHeight, links)
        else -> Txt(styled(block.runs, c, links), c.text, size, lineHeight = lineHeight)
    }
}

// Each column is as wide as its widest cell, up to a limit where the text wraps.
@Composable
private fun MdTable(rows: List<List<List<Span>>>, size: TextUnit, lineHeight: TextUnit, links: ChannelLinks?) {
    val c = colors
    val shape = RoundedCornerShape(Radius.md)
    val columns = rows.maxOf { it.size }
    Layout({
        rows.forEachIndexed { r, row ->
            repeat(columns) { i ->
                Box(Modifier.background(if (r == 0) c.surface else Color.Transparent).drawBehind {
                    if (i > 0) drawLine(c.border, Offset.Zero, Offset(0f, this.size.height), 1.dp.toPx())
                    if (r > 0) drawLine(c.border, Offset.Zero, Offset(this.size.width, 0f), 1.dp.toPx())
                }.padding(horizontal = 10.dp, vertical = 6.dp)) {
                    Txt(styled(row.getOrNull(i).orEmpty(), c, links), c.text, size, weight = if (r == 0) FontWeight.W600 else FontWeight.W400, lineHeight = lineHeight)
                }
            }
        }
    }, Modifier.horizontalScroll(rememberScrollState()).clip(shape).border(1.dp, c.border, shape)) { cells, _ ->
        val widths = (0 until columns).map { i -> rows.indices.maxOf { cells[it * columns + i].maxIntrinsicWidth(Constraints.Infinity) }.coerceAtMost(280.dp.roundToPx()) }
        val heights = rows.indices.map { r -> (0 until columns).maxOf { cells[r * columns + it].maxIntrinsicHeight(widths[it]) } }
        val placed = cells.mapIndexed { n, cell -> cell.measure(Constraints.fixed(widths[n % columns], heights[n / columns])) }
        layout(widths.sum(), heights.sum()) {
            placed.forEachIndexed { n, cell -> cell.place(widths.take(n % columns).sum(), heights.take(n / columns).sum()) }
        }
    }
}

// The message's own server, and how to name and open a channel on any joined server.
class ChannelLinks(val host: String, val name: (String, String) -> String?, val open: (String, String) -> Unit)

fun Shell.channelLinks(host: String) = ChannelLinks(host, { h, id -> connections[h]?.channels?.firstOrNull { it.id == id }?.name }, ::goToChannel)

// A mention of you gets a tint behind it, like the phone app; an unknown channel reads as private.
fun styled(runs: List<Span>, c: GrytColors, links: ChannelLinks? = null) = buildAnnotatedString {
    for (s in runs) {
        val named = s.host?.let { h -> s.channel?.let { links?.name?.invoke(h, it) } }
        val text = named?.let { "#$it" } ?: s.text
        val style = if (named != null) "channel" else s.style
        val marks = SpanStyle(
            fontWeight = if (s.bold) FontWeight.W700 else null,
            fontStyle = if (s.italic) FontStyle.Italic else null,
            textDecoration = if (s.strike) TextDecoration.LineThrough else null,
            fontFamily = if (s.code) FontFamily.Monospace else null,
        )
        val tint = (if (c.bg.luminance() < 0.5f) s.color else s.colorLight)?.takeIf { !c.inked }?.let(::parseHex) ?: c.accentText
        val token = when (style) {
            "hit" -> SpanStyle(color = tint, fontWeight = FontWeight.W800)
            "token", "channel" -> SpanStyle(color = tint, fontWeight = FontWeight.W600)
            "private" -> SpanStyle(color = c.muted, fontWeight = FontWeight.W600)
            else -> null
        }
        val pilled = s.code || style == "hit"
        val pill = c.surfaceHover.toArgb().toString()
        // Thin spaces that don't break, so the pill has room next to the words around it.
        if (pilled) { pushStringAnnotation(if (s.code) PILL_CODE else PILL, pill); append('\u202F') }
        withStyle(marks) {
            val href = s.href
            val channel = s.channel
            if (style == "link" && href != null) {
                withLink(LinkAnnotation.Url(href, TextLinkStyles(SpanStyle(color = c.accentText, textDecoration = TextDecoration.Underline)))) { append(text) }
            } else if (style == "channel" && channel != null && links != null) {
                withLink(LinkAnnotation.Clickable("channel", TextLinkStyles(token)) { links.open(s.host ?: links.host, channel) }) { append(text) }
            } else if (token != null) withStyle(token) { append(text) } else append(text)
        }
        if (pilled) { append('\u202F'); pop() }
    }
}

private const val PILL = "pill"
private const val PILL_CODE = "pill-code"

// A span's own background is a hard box, so the colour behind a mention or code is drawn here, round.
fun DrawScope.pills(text: AnnotatedString, layout: TextLayoutResult) {
    val out = 2.dp.toPx()
    for (tag in listOf(PILL, PILL_CODE)) for (pill in text.getStringAnnotations(tag, 0, text.length)) {
        for (line in layout.getLineForOffset(pill.start)..layout.getLineForOffset((pill.end - 1).coerceAtLeast(pill.start))) {
            val from = maxOf(pill.start, layout.getLineStart(line))
            val to = minOf(pill.end, layout.getLineEnd(line, visibleEnd = true))
            if (to <= from) continue
            val left = layout.getHorizontalPosition(from, true) - out
            val right = (if (to == layout.getLineEnd(line, visibleEnd = true)) layout.getLineRight(line) else layout.getHorizontalPosition(to, true)) + out
            val size = Size(right - left, layout.getLineBottom(line) - layout.getLineTop(line))
            drawRoundRect(Color(pill.item.toInt()), Offset(left, layout.getLineTop(line)), size, CornerRadius(if (tag == PILL) size.height / 2 else 6.dp.toPx()))
        }
    }
}

fun AnnotatedString.hasPills() = getStringAnnotations(PILL, 0, length).isNotEmpty() || getStringAnnotations(PILL_CODE, 0, length).isNotEmpty()
