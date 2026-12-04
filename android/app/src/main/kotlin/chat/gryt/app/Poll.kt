package chat.gryt.app

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.json.JSONObject

// TS Poll: options until you vote, bars after. Holding an option lists who picked it, unless the poll is anonymous.
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun PollCard(poll: JSONObject, vote: (List<Int>) -> Unit) {
    val c = colors
    var shown by remember { mutableStateOf<Int?>(null) }
    val results = poll.optBoolean("results")
    val canVote = poll.optBoolean("vote")
    val card = RoundedCornerShape(16.dp)
    Column(
        Modifier.padding(top = 6.dp).fillMaxWidth().clip(card).background(c.surfaceRaised).border(1.dp, c.border, card).padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Txt(poll.getString("question"), c.text, 16.sp, weight = FontWeight.W700)
        poll.text("hint")?.let { Txt(it, c.muted, 13.sp) }
        poll.getJSONArray("options").objects().forEachIndexed { i, o ->
            val picked = o.optBoolean("picked")
            val pct = o.optInt("pct")
            val voters = o.text("voters")
            val shape = RoundedCornerShape(12.dp)
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Box(
                    Modifier.fillMaxWidth().heightIn(min = 44.dp).clip(shape).background(c.surface).border(1.dp, if (picked) c.accent else c.border, shape)
                        .clearAndSetSemantics { contentDescription = o.getString("label"); selected = picked }
                        .combinedClickable(
                            enabled = canVote || voters != null,
                            role = if (canVote) Role.Button else null,
                            onLongClick = voters?.let { { shown = if (shown == i) null else i } },
                        ) { if (canVote) vote(o.getJSONArray("choices").let { a -> (0 until a.length()).map(a::getInt) }) },
                    contentAlignment = Alignment.CenterStart,
                ) {
                    if (results) Box(Modifier.matchParentSize()) { Box(Modifier.fillMaxHeight().fillMaxWidth(pct / 100f).background(if (picked || o.optBoolean("winner")) c.accent.copy(alpha = 0.2f) else c.surfaceHover)) }
                    Row(Modifier.padding(horizontal = 14.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        if (!results) Box(Modifier.size(18.dp).border(2.dp, c.muted, RoundedCornerShape(if (poll.optBoolean("multi")) 5.dp else 9.dp)))
                        else if (picked) IconView(Icon.CheckCircleFill, 18.dp, c.accent)
                        Txt(o.getString("text"), c.text, 15.sp, Modifier.weight(1f), weight = if (o.optBoolean("winner")) FontWeight.W700 else FontWeight.W400)
                        if (results) {
                            Txt("$pct%", c.text, 15.sp, weight = FontWeight.W700)
                            Txt(o.getString("votes"), c.muted, 13.sp, Modifier.width(56.dp), align = TextAlign.End)
                        }
                    }
                }
                if (shown == i && voters != null) Txt(voters, c.muted, 13.sp, Modifier.padding(horizontal = 4.dp))
            }
        }
        val takeBack = poll.optBoolean("take_back")
        Row(verticalAlignment = Alignment.CenterVertically) {
            Txt(poll.getString("footer") + if (takeBack) " · " else "", c.muted, 13.sp)
            if (takeBack) Txt("Take back vote", c.accent, 13.sp, Modifier.clickable(role = Role.Button) { vote(emptyList()) })
        }
        poll.text("roles")?.let { Txt(it, c.muted, 13.sp) }
    }
}
