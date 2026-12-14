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
import androidx.compose.runtime.DisposableEffect
import androidx.compose.ui.platform.LocalLifecycleOwner
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import kotlinx.coroutines.delay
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
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.layout.layout
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import org.json.JSONArray
import org.json.JSONObject

// TS Poll: options until you vote, bars after. Holding an option lists who picked it, unless the poll is anonymous.
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun PollCard(poll: JSONObject, vote: (List<Int>) -> Unit) {
    val deadline = poll.optLong("deadline_ms", Long.MAX_VALUE)
    val finalView = poll.optJSONObject("final_view")
    fun expired() = System.currentTimeMillis() >= deadline
    var ended by remember(poll) { mutableStateOf(expired()) }
    if (finalView != null) {
        val lifecycle = LocalLifecycleOwner.current.lifecycle
        DisposableEffect(lifecycle, poll) {
            val observer = LifecycleEventObserver { _, event ->
                if (event == Lifecycle.Event.ON_RESUME) ended = expired()
            }
            lifecycle.addObserver(observer)
            onDispose { lifecycle.removeObserver(observer) }
        }
        LaunchedEffect(poll, ended) {
            while (!ended) {
                val remaining = deadline - System.currentTimeMillis()
                if (remaining <= 0) {
                    ended = true
                    break
                }
                delay(remaining.coerceAtMost(1000L))
            }
        }
    }
    val display = if (ended && finalView != null) finalView else poll
    PollBody(display) { if (!expired()) vote(it) }
}

@Composable
private fun PollBody(poll: JSONObject, vote: (List<Int>) -> Unit) {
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

data class PollRole(val id: String, val name: String, val color: String?)

private val durations = listOf("1 hour" to 3600, "1 day" to 86400, "2 days" to 172_800, "1 week" to 604_800, "Never" to null)

// TS PollSheet: one empty option stays at the end to type into, up to ten.
@Composable
fun PollSheet(connection: ServerConnection, conversationId: String) {
    val c = colors
    var question by remember { mutableStateOf("") }
    var options by remember { mutableStateOf(listOf("", "")) }
    var multi by remember { mutableStateOf(false) }
    var anonymous by remember { mutableStateOf(false) }
    var duration by remember { mutableStateOf<Int?>(86400) }
    var limitRoles by remember { mutableStateOf(false) }
    var picked by remember { mutableStateOf(listOf<String>()) }
    var tried by remember { mutableStateOf(false) }
    val close = { connection.polling = false }
    BackHandler(onBack = close)
    val filled = options.map { it.trim() }.filter { it.isNotEmpty() }
    val repeated = filled.map { it.lowercase() }.toSet().size != filled.size
    val problem = when {
        question.isBlank() -> "Add a question first."
        filled.size < 2 -> "Add at least two options."
        repeated -> "Two of the options are the same."
        limitRoles && picked.isEmpty() -> "Pick at least one role."
        else -> null
    }
    val setOption = { i: Int, v: String ->
        val next = options.toMutableList().also { it[i] = v.take(100) }
        if (next.none { it.isBlank() } && next.size < 10) next += ""
        options = next
    }
    val move = { from: Int, to: Int -> if (to in options.indices) options = options.toMutableList().also { java.util.Collections.swap(it, from, to) } }
    val first = remember { FocusRequester() }
    LaunchedEffect(Unit) { first.requestFocus() }
    val card = RoundedCornerShape(26.dp)
    Column(
        Modifier.fillMaxSize().background(Scrim).clickable(remember { MutableInteractionSource() }, null, onClick = close)
            .padding(WindowInsets.systemBars.union(WindowInsets.ime).asPaddingValues()).padding(space(3.5f)),
        verticalArrangement = Arrangement.Bottom,
    ) {
        Column(
            Modifier.fillMaxWidth().clip(card).background(c.surfaceRaised).border(1.dp, c.border, card)
                .clickable(remember { MutableInteractionSource() }, null) {}.verticalScroll(rememberScrollState()).padding(space(4)),
            verticalArrangement = Arrangement.spacedBy(space(4)),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Txt("Cancel", c.accent, 16.sp, Modifier.clickable(role = Role.Button, onClick = close))
                Txt("New poll", c.text, 17.sp, Modifier.weight(1f), weight = FontWeight.W700, align = TextAlign.Center)
                Txt("Post", if (problem == null) c.accent else c.muted, 16.sp, Modifier.clickable(role = Role.Button) {
                    tried = true
                    if (problem == null) {
                        connection.ask(JSONObject().put("type", "poll").put("conversation_id", conversationId).put("question", question.trim()).put("options", JSONArray(filled))
                            .put("multi", multi).put("anonymous", anonymous).put("ends_in_seconds", duration ?: JSONObject.NULL).put("allowed_roles", if (limitRoles) JSONArray(picked) else JSONObject.NULL))
                        close()
                    }
                }, weight = FontWeight.W700)
            }
            if (tried && problem != null) Txt(problem, c.danger, 13.sp)
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Txt("Question", c.muted, 13.sp, weight = FontWeight.W700)
                PollField(question, "What are we playing Friday?", "Question", Modifier.focusRequester(first)) { question = it.take(300) }
            }
            Column(verticalArrangement = Arrangement.spacedBy(space(2))) {
                Txt("Options", c.muted, 13.sp, weight = FontWeight.W700)
                options.forEachIndexed { i, o ->
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        PollField(o, if (i < 2) "Option ${i + 1}" else "Add an option", "Option ${i + 1}", Modifier.weight(1f)) { setOption(i, it) }
                        if (o.isNotBlank()) {
                            PollIcon(Icon.ArrowUpBold, "Move option ${i + 1} up", i > 0) { move(i, i - 1) }
                            PollIcon(Icon.ArrowDownBold, "Move option ${i + 1} down", options.getOrNull(i + 1)?.isNotBlank() == true) { move(i, i + 1) }
                            PollIcon(Icon.XBold, "Remove option ${i + 1}", true) { options = options.filterIndexed { j, _ -> j != i }.let { it + List(maxOf(0, 2 - it.size)) { "" } } }
                        }
                    }
                }
                if (repeated) Txt("Two of the options are the same.", c.danger, 13.sp)
            }
            Column(Modifier.layout { m, cs ->
                val inset = space(4).roundToPx()
                val p = m.measure(cs.copy(minWidth = cs.maxWidth + 2 * inset, maxWidth = cs.maxWidth + 2 * inset))
                layout(cs.maxWidth, p.height) { p.place(-inset, 0) }
            }) {
                SwitchRow("Allow more than one answer", "People can pick several options.", multi) { multi = it }
                SwitchRow("Anonymous", "Nobody sees who voted for what, only the totals.", anonymous) { anonymous = it }
                SwitchRow("Only some roles can answer", "Everyone else sees the results.", limitRoles) { limitRoles = it }
            }
            if (limitRoles) Pills {
                connection.pollRoles.orEmpty().forEach { r ->
                    val on = r.id in picked
                    PollPill(on, { picked = if (on) picked - r.id else picked + r.id }) {
                        r.color?.let(::parseHex)?.let { Box(Modifier.size(10.dp).clip(CircleShape).background(it)) }
                        Txt(r.name, c.text, 14.sp, oneLine = true)
                    }
                }
            }
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Txt("Ends", c.muted, 13.sp, weight = FontWeight.W700)
                Pills { durations.forEach { (label, seconds) -> PollPill(duration == seconds, { duration = seconds }) { Txt(label, c.text, 14.sp, oneLine = true) } } }
            }
        }
    }
}

@Composable
private fun Pills(content: @Composable () -> Unit) =
    Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) { content() }

@Composable
private fun PollPill(on: Boolean, onClick: () -> Unit, content: @Composable () -> Unit) {
    val c = colors
    Row(
        Modifier.height(36.dp).clip(CircleShape).background(if (on) c.accent.copy(alpha = 0.16f) else c.surfaceRaised).border(1.dp, if (on) c.accent else c.border, CircleShape)
            .semantics { selected = on }.clickable(role = Role.Button, onClick = onClick).padding(horizontal = 14.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) { content() }
}

@Composable
private fun PollIcon(icon: Icon, name: String, on: Boolean, onClick: () -> Unit) =
    Box(Modifier.size(32.dp, 44.dp).semantics { contentDescription = name }.clickable(role = Role.Button, onClick = onClick), contentAlignment = Alignment.Center) {
        IconView(icon, 18.dp, colors.muted.copy(alpha = if (on) 1f else 0.3f))
    }

@Composable
private fun PollField(value: String, placeholder: String, name: String, modifier: Modifier = Modifier, onChange: (String) -> Unit) {
    val c = colors
    val shape = RoundedCornerShape(12.dp)
    BasicTextField(
        value, onChange,
        modifier.fillMaxWidth().heightIn(min = 44.dp).clip(shape).background(c.surface).border(1.dp, c.border, shape).semantics { contentDescription = name },
        textStyle = TextStyle(color = c.text, fontSize = 16.sp, fontFamily = Atkinson),
        singleLine = true,
        cursorBrush = SolidColor(c.accent),
        decorationBox = { inner ->
            Box(Modifier.padding(horizontal = 14.dp, vertical = 12.dp)) {
                if (value.isEmpty()) Txt(placeholder, c.muted, 16.sp, oneLine = true)
                inner()
            }
        },
    )
}
