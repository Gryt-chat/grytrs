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
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.json.JSONObject


@Composable
fun ServerScreen(shell: Shell) {
    val connection = shell.connection
    if (shell.servers.isEmpty() || connection == null) {
        NoServers(shell)
        return
    }
    Column(Modifier.fillMaxSize().background(colors.bg)) {
        ServerHeader(shell, connection)
        when (val status = connection.status) {
            ConnectionStatus.Ready -> ServerBody(shell, connection)
            else -> Status(shell, connection, status)
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun ServerHeader(shell: Shell, connection: ServerConnection) {
    val c = colors
    val server = shell.server ?: connection.server
    val title = server.name.ifEmpty { server.host }
    val status = connection.status
    val line = when {
        status is ConnectionStatus.Error -> (if (status.code != null) "Couldn’t join" else "Can’t reach it") to c.warning8
        status == ConnectionStatus.Ready && !connection.online -> "Reconnecting…" to c.warning8
        status == ConnectionStatus.Connecting -> "Connecting…" to c.muted
        else -> null
    }
    val here = connection.members.count { it.presence.isNotEmpty() && it.presence != "offline" }
    Row(
        Modifier.padding(WindowInsets.statusBars.asPaddingValues())
            .padding(top = space(1.5f), bottom = space(2), start = space(3), end = space(3)),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(space(2)),
    ) {
        Row(
            Modifier.weight(1f).heightIn(min = 44.dp).clip(RoundedCornerShape(Radius.md))
                .combinedClickable(onLongClick = { serverMenu(shell, server) }) { shell.switcherOpen = true }
                .padding(space(1)),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(space(2)),
        ) {
            ServerIcon(44.dp, Modifier.alpha(if (status is ConnectionStatus.Error) 0.6f else 1f))
            Column(Modifier.weight(1f)) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Txt(title, c.text, 24.sp, Modifier.weight(1f, fill = false), weight = FontWeight.W700, letterSpacing = (-0.4).sp, oneLine = true)
                    IconView(Icon.CaretDownBold, 18.dp, c.muted)
                }
                if (line != null) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        Box(Modifier.size(8.dp).clip(CircleShape).background(line.second))
                        Txt(line.first, line.second, 13.sp, weight = FontWeight.W500, oneLine = true)
                    }
                } else if (here > 0) {
                    Txt("$here online", c.muted, 13.sp, oneLine = true)
                }
            }
        }
        if (!membersColumn(shell)) {
            Box(
                Modifier.alpha(if (status == ConnectionStatus.Ready) 1f else 0.35f).size(42.dp).clip(CircleShape).background(c.surface)
                    .border(1.dp, c.border, CircleShape).semantics { contentDescription = "Who’s about" }
                    .clickable(role = Role.Button) {
                        if (status == ConnectionStatus.Ready) shell.membersOpen = true else shell.show("Not in yet", "The member list shows up once you’ve joined.")
                    },
                contentAlignment = Alignment.Center,
            ) { IconView(Icon.UsersThreeBold, 20.dp, c.text) }
        }
    }
}

@Composable
fun ServerIcon(size: Dp, modifier: Modifier = Modifier) {
    Box(modifier.size(size).clip(RoundedCornerShape(Radius.md)).background(colors.surfaceHover), contentAlignment = Alignment.Center) {
        IconView(Icon.PlanetFill, size / 2, colors.muted)
    }
}

@Composable
private fun Status(shell: Shell, connection: ServerConnection, status: ConnectionStatus) {
    val c = colors
    val server = shell.server ?: connection.server
    val name = server.name.ifEmpty { server.host }
    val needsAccount = status is ConnectionStatus.Error && status.code in setOf("account_required", "identity_tier_refused")
    if (status is ConnectionStatus.Error && !needsAccount) {
        Column(
            Modifier.fillMaxSize().padding(start = space(8), end = space(8), bottom = Bar.space()),
            verticalArrangement = Arrangement.spacedBy(space(3), Alignment.CenterVertically),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Box(Modifier.size(64.dp).clip(CircleShape).background(c.surface), contentAlignment = Alignment.Center) {
                IconView(Icon.Plugs, 28.dp, c.muted)
            }
            Txt(if (status.code != null) "Couldn’t join $name" else "$name isn’t answering", c.text, 19.sp, Modifier.padding(top = space(1)), weight = FontWeight.W700, align = TextAlign.Center)
            Txt(status.message, c.muted, 15.sp, lineHeight = 21.sp, align = TextAlign.Center)
            Row(Modifier.padding(top = space(2)), horizontalArrangement = Arrangement.spacedBy(space(2.5f))) {
                GrytButton("Try now", size = ButtonSize.Medium, icon = { IconView(Icon.ArrowClockwiseBold, 17.dp, c.onAccent) }) { connection.reconnect() }
                GrytButton("Switch server", Tone.Neutral, size = ButtonSize.Medium) { shell.switcherOpen = true }
            }
            if (name != server.host) Txt(server.host, c.muted, 12.sp, Modifier.padding(top = space(2)))
        }
        return
    }
    val (title, detail) = when (status) {
        is ConnectionStatus.Error -> "Could not join" to status.message
        else -> "Connecting" to "Opening a socket to the server."
    }
    Column(
        Modifier.fillMaxSize().padding(space(8)),
        verticalArrangement = Arrangement.spacedBy(space(3), Alignment.CenterVertically),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        if (status == ConnectionStatus.Connecting) Spinner(c.muted) else IconView(Icon.Plugs, 36.dp, c.muted)
        Txt(title, c.text, 18.sp, weight = FontWeight.W600, align = TextAlign.Center)
        Txt(detail, c.muted, 15.sp, lineHeight = 21.sp, align = TextAlign.Center)
        if (needsAccount) GrytButton("Sign in to join") { shell.signIn() }
    }
}

@Composable
private fun ServerBody(shell: Shell, connection: ServerConnection) {
    val c = colors
    val channels = connection.channels
    if (channels.isEmpty()) {
        Box(Modifier.fillMaxSize().padding(space(8)), contentAlignment = Alignment.Center) {
            Txt("This server has no channels yet.", c.muted, 15.sp, align = TextAlign.Center)
        }
        return
    }
    val offline = !connection.online
    connection.notifyMenu?.let { menu ->
        LaunchedEffect(menu) {
            connection.notifyMenu = null
            val host = menu.getString("host")
            val id = menu.getString("conversation_id")
            val choices = menu.getJSONArray("choices").let { a -> (0 until a.length()).map { a.getJSONObject(it) } }
            shell.sheet = Sheet("Notifications", menu.getString("message"), choices.map { ch ->
                val level = ch.optString("level").takeIf { !ch.isNull("level") }
                SheetOption(ch.getString("label")) { shell.setNotify(mapOf("host" to host, "conversation_id" to id) + (level?.let { mapOf("level" to it) } ?: emptyMap())) }
            })
        }
    }
    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(top = space(2), bottom = space(2) + Bar.space())) {
        val card = RoundedCornerShape(Radius.lg)
        Column(
            Modifier.alpha(if (offline) 0.45f else 1f).padding(start = space(4), end = space(4), top = space(2)).fillMaxWidth()
                .clip(card).background(c.surface).border(1.dp, c.border, card),
        ) {
            val shown = if (twoPane(shell)) openChannel(shell, connection)?.id else null
            channels.forEachIndexed { i, channel ->
                val seats = connection.voiceSeats[channel.id].orEmpty()
                ChannelRow(
                    channel, last = i == channels.lastIndex && seats.isEmpty(), open = channel.id == shown, live = connection.call?.channelId == channel.id,
                    unread = (connection.unread[channel.id] ?: 0) + (connection.threadUnreadIn[channel.id] ?: 0), mentions = connection.mentions[channel.id] ?: 0,
                    onHold = {
                        val read = SheetOption("Mark as read") { connection.markRead(channel.id) }.takeIf { (connection.unread[channel.id] ?: 0) + (connection.threadUnreadIn[channel.id] ?: 0) + (connection.mentions[channel.id] ?: 0) > 0 }
                        val perms = SheetOption("Channel permissions") { connection.openScope(channel) }.takeIf { connection.may(channel.id, "manage_channels") }
                        val notify = SheetOption("Notifications") { connection.ask(JSONObject(mapOf("type" to "notify_menu", "conversation_id" to channel.id))) }
                        shell.sheet = Sheet(channel.name, null, listOfNotNull(read, perms, notify))
                    },
                ) {
                    if (channel.kind == "voice") shell.joinVoice(channel) else shell.channelId = channel.id
                }
                if (seats.isNotEmpty()) VoiceSeats(seats) { shell.picture(connection, it) }
            }
        }
        if (offline) {
            Txt(
                "The connection dropped a moment ago. The channels stay as they were until it’s back.", c.muted, 13.sp,
                Modifier.padding(start = space(6.5f), end = space(6.5f), top = space(3.5f)), lineHeight = 19.sp,
            )
        }
    }
}

@Composable
@OptIn(ExperimentalFoundationApi::class)
private fun ChannelRow(channel: Channel, last: Boolean, open: Boolean, live: Boolean, unread: Int, mentions: Int, onHold: () -> Unit, onClick: () -> Unit) {
    val c = colors
    val loud = unread + mentions > 0
    val voice = channel.kind == "voice"
    Row(
        Modifier.fillMaxWidth().background(if (open) c.surfaceHover else Color.Transparent)
            .combinedClickable(onLongClick = onHold, onClick = onClick).padding(start = space(3.5f)),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(space(3)),
    ) {
        Box(Modifier.size(34.dp).clip(RoundedCornerShape(11.dp)).background(c.surfaceRaised), contentAlignment = Alignment.Center) {
            IconView(if (voice) Icon.SpeakerHighFill else if (channel.forum) Icon.ChatsTeardropFill else Icon.HashBold, 17.dp, if (live) c.success else if (loud) c.text else c.muted)
        }
        Box(
            Modifier.weight(1f).heightIn(min = 52.dp).drawBehind {
                if (!last) drawLine(c.border, Offset(0f, size.height - 0.5.dp.toPx()), Offset(size.width, size.height - 0.5.dp.toPx()), 1.dp.toPx())
            }.padding(end = space(3.5f)),
            contentAlignment = Alignment.CenterStart,
        ) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(space(2))) {
                Txt(channel.name, c.text, 16.sp, Modifier.weight(1f), weight = if (loud || live) FontWeight.W700 else FontWeight.W500, oneLine = true)
                UnreadPill(unread, mentions)
            }
        }
    }
}

@Composable
private fun NoServers(shell: Shell) {
    val c = colors
    Column(
        Modifier.fillMaxSize().background(c.bg).padding(space(8)),
        verticalArrangement = Arrangement.spacedBy(space(4), Alignment.CenterVertically),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Box(Modifier.size(88.dp).clip(CircleShape).background(c.surfaceRaised), contentAlignment = Alignment.Center) {
            IconView(Icon.PlanetFill, 40.dp, c.muted)
        }
        Column(verticalArrangement = Arrangement.spacedBy(space(2))) {
            Txt("No servers yet", c.text, 24.sp, Modifier.fillMaxWidth(), weight = FontWeight.W700, align = TextAlign.Center)
            Txt(
                "Every Gryt server is run by somebody who uses it. Join one with an invite, or with its address if you know it.",
                c.muted, 16.sp, Modifier.fillMaxWidth(), lineHeight = 22.sp, align = TextAlign.Center,
            )
        }
        Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(space(1))) {
            GrytButton("Add a server") { shell.addServerOpen = true }
            GrytButton("Link this device", Tone.Ghost) {
                shell.tab = Tab.You
                shell.youPage = YouPage.LinkThis
            }
        }
    }
}
