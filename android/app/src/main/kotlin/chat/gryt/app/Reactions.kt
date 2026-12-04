package chat.gryt.app

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties

data class ReactionView(val src: String, val count: Int, val mine: Boolean, val people: List<Person>, val label: String)

// TS Reactions: tap toggles yours, hold lists who reacted. Without add_reactions the counts still show.
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun ReactionChips(shell: Shell, connection: ServerConnection, message: ChatMessage) {
    var shown by remember { mutableStateOf<String?>(null) }
    val toggle = connection.may(message.conversation, "add_reactions")
    FlowRow(Modifier.padding(top = 6.dp), horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        message.reactions.forEach { r ->
            Chip(r.src, r.count, r.mine, 15, shell.image(connection.emojiPicture(r.src)), Modifier
                .semantics { contentDescription = r.label; selected = r.mine }
                .combinedClickable(onLongClickLabel = "See who reacted", onLongClick = { shown = r.src }) { if (toggle) connection.react(message, r.src) })
        }
        if (toggle) Box(
            Modifier.size(30.dp).clip(CircleShape).border(1.dp, colors.border, CircleShape).semantics { contentDescription = "Add a reaction" }.clickable(role = Role.Button) { connection.pickEmoji(message) },
            contentAlignment = Alignment.Center,
        ) { IconView(Icon.Smiley, 16.dp, colors.muted) }
    }
    if (shown != null && message.reactions.isNotEmpty()) ReactionPeople(shell, connection, message.reactions, shown!!, { shown = it }) { shown = null }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun ReactionPeople(shell: Shell, connection: ServerConnection, reactions: List<ReactionView>, tab: String, pick: (String) -> Unit, onClose: () -> Unit) {
    val c = colors
    val r = reactions.firstOrNull { it.src == tab } ?: reactions[0]
    Dialog(onClose, DialogProperties(usePlatformDefaultWidth = false)) {
        Box(Modifier.fillMaxSize().background(Color(5, 6, 10, 158)).clickable(remember { MutableInteractionSource() }, null, onClick = onClose), contentAlignment = Alignment.BottomCenter) {
            val shape = RoundedCornerShape(topStart = 18.dp, topEnd = 18.dp)
            Column(
                Modifier.fillMaxWidth().heightIn(max = 420.dp).clip(shape).background(c.surface).clickable(remember { MutableInteractionSource() }, null) {}
                    .padding(bottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding() + space(4)),
            ) {
                FlowRow(Modifier.padding(horizontal = space(3), vertical = space(4)), horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    reactions.forEach { x ->
                        Chip(x.src, x.count, x.src == r.src, 16, shell.image(connection.emojiPicture(x.src)), Modifier.semantics { contentDescription = "${x.src}, ${x.count}"; selected = x.src == r.src }.clickable(role = Role.Button) { pick(x.src) })
                    }
                }
                Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = space(4))) {
                    r.people.forEach { p ->
                        Row(Modifier.padding(vertical = space(2)), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(space(3))) {
                            Avatar(32.dp, picture = shell.picture(connection, p.id))
                            Txt(p.nickname.orEmpty(), c.text, 15.sp, oneLine = true)
                        }
                    }
                    val unnamed = r.count - r.people.size
                    if (unnamed > 0) Txt(if (r.people.isEmpty()) "$unnamed ${if (unnamed == 1) "person" else "people"}" else "and $unnamed more", c.muted, 14.sp, Modifier.padding(vertical = 10.dp))
                }
            }
        }
    }
}

@Composable
private fun Chip(src: String, count: Int, on: Boolean, label: Int, picture: ImageBitmap?, modifier: Modifier) {
    val c = colors
    val shape = RoundedCornerShape(50)
    Row(
        modifier.heightIn(min = 30.dp).clip(shape).background(if (on) c.accent.copy(alpha = 0.16f) else c.surfaceRaised).border(1.dp, if (on) c.accent else c.border, shape).padding(horizontal = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        EmojiGlyph(src, label, picture)
        Txt("$count", if (on) c.accent else c.muted, 13.sp, weight = FontWeight.W600)
    }
}

// A server's own emoji is its picture; anything else, or one not loaded yet, is the text.
@Composable
fun EmojiGlyph(src: String, size: Int, picture: ImageBitmap?) {
    if (picture != null) Image(picture, null, Modifier.size((size * 1.2f).dp)) else Txt(src, colors.text, size.sp)
}

// The quick row over the hold menu: the six you use most on this server.
@Composable
fun QuickReactions(list: List<String>, more: (() -> Unit)? = null, emoji: @Composable (String) -> ImageBitmap? = { null }, pick: (String) -> Unit) {
    val c = colors
    val shape = RoundedCornerShape(50)
    Row(Modifier.clip(shape).background(c.surfaceRaised).border(1.dp, c.border, shape).padding(4.dp), horizontalArrangement = Arrangement.spacedBy(2.dp)) {
        list.forEach { src ->
            Box(
                Modifier.size(40.dp).clip(CircleShape).semantics { contentDescription = "React with $src" }.clickable(role = Role.Button) { pick(src) },
                contentAlignment = Alignment.Center,
            ) { EmojiGlyph(src, 22, emoji(src)) }
        }
        if (more != null) Box(
            Modifier.size(40.dp).clip(CircleShape).background(c.surface).semantics { contentDescription = "More emoji" }.clickable(role = Role.Button, onClick = more),
            contentAlignment = Alignment.Center,
        ) { IconView(Icon.PlusBold, 18.dp, c.text) }
    }
}
