package chat.gryt.app

import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.min
import androidx.compose.ui.unit.sp
import chat.gryt.core.tr

class MemberGroup(val key: String, val title: String, val members: List<Member>)

fun groupMembers(members: List<Member>): List<MemberGroup> {
    val (gone, here) = members.sortedBy { it.name.lowercase() }.partition { it.presence.isEmpty() || it.presence == "offline" }
    return listOfNotNull(
        here.takeIf { it.isNotEmpty() }?.let { MemberGroup("members", tr("Members"), it) },
        gone.takeIf { it.isNotEmpty() }?.let { MemberGroup("offline", tr("Offline"), it) },
    )
}

@Composable
fun MembersDrawer(shell: Shell) {
    val c = colors
    val progress by animateFloatAsState(if (shell.membersOpen) 1f else 0f, tween(260), label = tr("members"))
    if (progress == 0f) return
    BackHandler(shell.membersOpen) { shell.membersOpen = false }
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val width = min(maxWidth * 0.84f, 380.dp)
        Box(
            Modifier.fillMaxSize().graphicsLayer { alpha = progress }.background(Scrim)
                .clickable(remember { MutableInteractionSource() }, null) { shell.membersOpen = false },
        )
        Column(
            Modifier.align(Alignment.CenterEnd).width(width).fillMaxHeight().graphicsLayer { translationX = (1 - progress) * width.toPx() }
                .background(c.surface).drawBehind { drawLine(c.border, Offset.Zero, Offset(0f, size.height), 1.dp.toPx()) }
                .clickable(remember { MutableInteractionSource() }, null) {}
                .padding(WindowInsets.systemBars.asPaddingValues()),
        ) { MembersList(shell, inline = false) }
    }
}

@Composable
fun MembersColumn(shell: Shell) {
    Column(Modifier.fillMaxSize().padding(WindowInsets.systemBars.asPaddingValues())) { MembersList(shell, inline = true) }
}

@Composable
private fun MembersList(shell: Shell, inline: Boolean) {
    val c = colors
    val members = shell.connection?.members.orEmpty()
    Row(
        Modifier.fillMaxWidth().drawBehind { drawLine(c.border, Offset(0f, size.height), Offset(size.width, size.height), 1.dp.toPx()) }
            .then(if (inline) Modifier.height(53.dp).padding(top = space(1)) else Modifier.padding(top = space(2), bottom = space(3)))
            .padding(horizontal = space(4)),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(space(2)),
    ) {
        Txt(tr("Members"), c.text, 19.sp, Modifier.weight(1f), weight = FontWeight.W700)
        Txt("${members.size}", c.muted, 13.sp)
        if (!inline) {
            Box(
                Modifier.size(32.dp).clip(CircleShape).semantics { contentDescription = tr("Close") }
                    .clickable(role = Role.Button) { shell.membersOpen = false },
                contentAlignment = Alignment.Center,
            ) { IconView(Icon.XBold, 20.dp, c.muted) }
        }
    }
    val groups = remember(members) { groupMembers(members) }
    // No keys: they'd make the list follow somebody who goes offline while you read it.
    LazyColumn(Modifier.fillMaxWidth(), contentPadding = PaddingValues(bottom = space(6))) {
        if (members.isEmpty()) item {
            Txt(tr("Waiting for the member list."), c.muted, 15.sp, Modifier.fillMaxWidth().padding(space(8)), align = TextAlign.Center)
        }
        for (group in groups) {
            item { Row(
                Modifier.padding(start = space(4), end = space(4), top = space(4), bottom = space(1)),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(space(2)),
            ) {
                Txt(group.title.uppercase(), c.muted, 11.5.sp, weight = FontWeight.W700, letterSpacing = 0.6.sp)
                Txt("${group.members.size}", c.muted, 11.5.sp)
            } }
            items(group.members, contentType = { "member" }) { member ->
                MemberRow(member, shell.image(member.picture, FACE), faded = group.key == "offline", onTap = { shell.activeHost?.let { shell.card = CardOpen(it, member) { shell.openMember(member) } } }) { shell.openMember(member) }
            }
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun MemberRow(member: Member, picture: ImageBitmap?, faded: Boolean, onTap: () -> Unit, onHold: () -> Unit) {
    val c = colors
    Row(
        Modifier.alpha(if (faded) 0.55f else 1f).padding(horizontal = space(2), vertical = 3.dp).fillMaxWidth()
            .clip(RoundedCornerShape(Radius.md)).combinedClickable(onLongClick = onHold, onLongClickLabel = tr("Actions"), onClick = onTap)
            .padding(horizontal = space(3), vertical = space(2)),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(space(3)),
    ) {
        Box {
            Avatar(32.dp, picture = picture)
            Box(
                Modifier.align(Alignment.BottomEnd).offset(1.dp, 1.dp).size(11.dp).clip(CircleShape).background(presenceColor(member.presence))
                    .border(2.dp, c.surface, CircleShape),
            )
        }
        Txt(member.name, c.text, 15.sp, Modifier.weight(1f), weight = FontWeight.W500, oneLine = true)
    }
}

@Composable
fun presenceColor(presence: String): Color = when (presence) {
    "in_voice" -> colors.accent
    "afk" -> colors.warning8
    "", "offline" -> colors.border
    else -> colors.success
}
