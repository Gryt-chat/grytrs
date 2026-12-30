package chat.gryt.app

import androidx.compose.ui.layout.ContentScale
import androidx.compose.foundation.Image
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.animation.animateContentSize
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.key
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.gryt.core.tr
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

@Composable
private fun ServerBanner(shell: Shell, look: ServerLook?, modifier: Modifier) {
    cardColor(look?.colour)?.let { Box(modifier.background(it)) }
    val art = look?.banner ?: return
    Box(modifier.background(colors.surfaceRaised)) {
        shell.image(art)?.let { Image(it, null, Modifier.matchParentSize(), contentScale = ContentScale.Crop) }
        look.video?.let { key(it) { BannerVideo(it, Modifier.matchParentSize()) } }
        Box(Modifier.matchParentSize().background(Brush.verticalGradient(0.3f to Color.Black.copy(alpha = 0.06f), 1f to Color.Black.copy(alpha = 0.72f))))
    }
}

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
    val look = server.look
    val ink = if (look?.banner != null) Color.White else cardColor(look?.ink)
    Box(
        Modifier.padding(WindowInsets.statusBars.asPaddingValues())
            .padding(top = space(1.5f), bottom = space(2), start = space(3), end = space(3))
            .clip(RoundedCornerShape(Radius.lg)).animateContentSize(),
    ) {
        ServerBanner(shell, look, Modifier.matchParentSize())
        Row(
            Modifier.then(if (look?.banner != null) Modifier.height(128.dp) else Modifier)
                .padding(if (ink == null) PaddingValues(start = space(1)) else PaddingValues(space(2))),
            verticalAlignment = if (look?.banner != null) Alignment.Bottom else Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(space(2)),
        ) {
            Box(Modifier.tourTarget("server-switcher").semantics { contentDescription = "Switch server" }.clickable(role = Role.Button) { shell.switcherOpen = true }) {
                ServerIcon(shell, server, 44.dp, Modifier.alpha(if (status is ConnectionStatus.Error) 0.6f else 1f))
            }
            Column(
                Modifier.weight(1f).heightIn(min = 44.dp).tourTarget("server-menu").clip(RoundedCornerShape(Radius.md))
                    .clickable(onClickLabel = "Server menu", role = Role.Button) { serverMenu(shell, server) },
                verticalArrangement = Arrangement.Center,
            ) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Txt(title, ink ?: c.text, 24.sp, Modifier.weight(1f, fill = false), weight = FontWeight.W700, letterSpacing = (-0.4).sp, oneLine = true)
                    IconView(Icon.CaretDownBold, 18.dp, ink ?: c.muted)
                }
                if (line != null) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        Box(Modifier.size(8.dp).clip(CircleShape).background(line.second))
                        Txt(line.first, ink ?: line.second, 13.sp, weight = FontWeight.W500, oneLine = true)
                    }
                } else if (here > 0) {
                    Txt("$here online", ink ?: c.muted, 13.sp, oneLine = true)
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
}

@Composable
fun ServerIcon(shell: Shell, server: JoinedServer, size: Dp, modifier: Modifier = Modifier) {
    val picture = shell.image("${if (server.secure == false) "http" else "https"}://${server.host}/icon")
    Box(modifier.size(size).clip(RoundedCornerShape(minOf(Radius.md, size * 0.3f))).background(colors.surfaceHover), contentAlignment = Alignment.Center) {
        if (picture == null) IconView(Icon.PlanetFill, size / 2, colors.muted) else Image(picture, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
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
    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(top = space(2), bottom = space(2) + Bar.space())) {
        val host = connection.server.host
        val shown = if (twoPane(shell)) openChannel(shell, connection)?.id else null
        Column(
            Modifier.alpha(if (offline) 0.45f else 1f).padding(start = space(4), end = space(4), top = space(2)).fillMaxWidth(),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            for (block in listBlocks(channels, connection.sidebar, connection.hideMuted) { "$host $it" in shell.closedFolders }) when (block.row.kind) {
                "folder" -> FolderRow(shell, connection, block.row, "$host ${block.row.id}" in shell.closedFolders)
                "spacer" -> Spacer(Modifier.height((block.row.spacer ?: 16).coerceIn(0, 500).dp))
                "separator" -> Row(Modifier.padding(vertical = 6.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(space(3))) {
                    Box(Modifier.weight(1f).height(1.dp).background(c.border))
                    block.row.label?.takeIf { it.isNotEmpty() }?.let {
                        Txt(it, c.muted, 13.sp, Modifier.widthIn(max = LABEL_MAX), oneLine = true)
                        Box(Modifier.weight(1f).height(1.dp).background(c.border))
                    }
                }
                else -> ChannelCard(shell, connection, block, shown)
            }
            if (connection.hideMuted && connection.sidebar.none { it.kind == "channel" }) {
                GrytButton("Show muted channels", Tone.Neutral, Modifier.align(Alignment.CenterHorizontally).padding(top = space(6)), ButtonSize.Medium) { connection.ask(JSONObject(mapOf("type" to "hide_muted", "on" to false))) }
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

// Capped rather than weighted: a weight would keep the line beside a short label from reaching the edge.
private val LABEL_MAX = 220.dp

private fun ServerConnection.waitingIn(id: String) = (unread[id] ?: 0) + (threadUnreadIn[id] ?: 0) to (mentions[id] ?: 0)

private fun moves(connection: ServerConnection, row: SidebarRow?): List<SheetOption> {
    fun move(up: Boolean) = connection.ask(JSONObject(mapOf("type" to "sidebar_move", "id" to row?.id, "up" to up)))
    return listOfNotNull(SheetOption(tr("Move up")) { move(true) }.takeIf { row?.up == true }, SheetOption(tr("Move down")) { move(false) }.takeIf { row?.down == true })
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun FolderRow(shell: Shell, connection: ServerConnection, row: SidebarRow, closed: Boolean) {
    val c = colors
    val inside = connection.sidebar.filter { it.parent == row.id }.mapNotNull { it.channelId }
    val waiting = inside.map { connection.waitingIn(it) }
    val (unread, mentions) = waiting.sumOf { it.first } to waiting.sumOf { it.second }
    val name = row.label?.ifEmpty { null } ?: "Folder"
    val hold = {
        val read = SheetOption("Mark as read") { inside.forEach(connection::markRead) }.takeIf { unread + mentions > 0 }
        val create = SheetOption("Create channel in this folder") { shell.channelEditing = ChannelEditing(folder = row.id) }.takeIf { connection.managesChannels }
        (listOfNotNull(read, create) + moves(connection, row)).takeIf { it.isNotEmpty() }?.let { shell.sheet = Sheet(name, null, it) }
        Unit
    }
    Row(
        Modifier.fillMaxWidth().heightIn(min = 34.dp).clip(RoundedCornerShape(Radius.md)).semantics(mergeDescendants = true) { stateDescription = if (closed) "Closed" else "Open" }
            .combinedClickable(role = Role.Button, onLongClick = hold) { shell.toggleFolder(connection.server.host, row.id) }.padding(horizontal = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(space(2)),
    ) {
        Txt(name, if (closed && unread + mentions > 0) c.text else c.muted, 13.sp, Modifier.widthIn(max = LABEL_MAX), weight = FontWeight.W600, oneLine = true)
        Box(Modifier.weight(1f).height(1.dp).background(c.border))
        if (closed) {
            if (inside.isNotEmpty()) Txt("${inside.size}", c.muted, 13.sp)
            UnreadPill(unread, mentions)
        }
        IconView(if (closed) Icon.CaretRightFill else Icon.CaretDownFill, 11.dp, c.muted)
    }
}

@Composable
private fun ChannelCard(shell: Shell, connection: ServerConnection, block: ListBlock, shown: String?) {
    val c = colors
    val card = RoundedCornerShape(Radius.lg)
    Column(Modifier.padding(start = if (block.row.depth > 0) 14.dp else 0.dp).fillMaxWidth().clip(card).background(c.surface).border(1.dp, c.border, card)) {
        block.channels.forEachIndexed { i, channel ->
            val seats = connection.voiceSeats[channel.id].orEmpty()
            val (unread, mentions) = connection.waitingIn(channel.id)
            val live = connection.call?.channelId == channel.id
            ChannelRow(
                channel, last = i == block.channels.lastIndex && seats.isEmpty(), open = channel.id == shown, live = live, unread = unread, mentions = mentions,
                onHold = {
                    val manages = connection.managesChannels
                    shell.sheet = Sheet(channel.name, null, listOfNotNull(
                        SheetOption("Mark as read") { connection.markRead(channel.id) }.takeIf { unread + mentions > 0 },
                        SheetOption("Open the chat") { shell.openVoiceChat(connection, channel) }.takeIf { live && channel.textInVoice },
                        SheetOption("Notifications") { connection.ask(JSONObject(mapOf("type" to "notify_menu", "conversation_id" to channel.id))) },
                        SheetOption("Edit channel") { shell.channelEditing = ChannelEditing(channel) }.takeIf { manages },
                        SheetOption("Channel permissions") { connection.openScope(channel) }.takeIf { manages },
                    ) + moves(connection, connection.sidebar.find { it.channelId == channel.id }) + listOfNotNull(
                        SheetOption("Delete channel", destructive = true) { shell.sheet = deleteChannel(connection, channel) }.takeIf { manages },
                    ))
                },
            ) {
                if (channel.kind == "voice") shell.joinVoice(channel) else shell.channelId = channel.id
            }
            if (seats.isNotEmpty()) VoiceSeats(seats) { shell.picture(connection, it) }
        }
    }
}

@Composable
@OptIn(ExperimentalFoundationApi::class)
private fun ChannelRow(channel: Channel, last: Boolean, open: Boolean, live: Boolean, unread: Int, mentions: Int, onHold: () -> Unit, onClick: () -> Unit) {
    val c = colors
    val loud = unread + mentions > 0
    Row(
        Modifier.fillMaxWidth().background(if (open) c.surfaceHover else Color.Transparent)
            .combinedClickable(onLongClick = onHold, onClick = onClick).alpha(if (channel.look.locked) 0.55f else 1f).padding(start = space(3.5f)),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(space(3)),
    ) {
        Box(Modifier.size(34.dp).clip(RoundedCornerShape(11.dp)).background(c.surfaceRaised), contentAlignment = Alignment.Center) {
            ChannelGlyph(channel, 17.dp, if (live) c.success else if (loud) c.text else c.muted, lock = true)
        }
        Box(
            Modifier.weight(1f).heightIn(min = 52.dp).drawBehind {
                if (!last) drawLine(c.border, Offset(0f, size.height - 0.5.dp.toPx()), Offset(size.width, size.height - 0.5.dp.toPx()), 1.dp.toPx())
            }.padding(end = space(3.5f)),
            contentAlignment = Alignment.CenterStart,
        ) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(space(2))) {
                Txt(channel.name, c.text, 16.sp, Modifier.weight(1f), weight = if (loud || live) FontWeight.W700 else FontWeight.W500, oneLine = true)
                ChannelBadges(channel.look.badges)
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
