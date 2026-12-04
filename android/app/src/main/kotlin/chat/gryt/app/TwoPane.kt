package chat.gryt.app

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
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
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

private const val TWO_PANE_MIN_WIDTH = 640
private const val MEMBERS_COLUMN_MIN_WIDTH = 1100
private val SIDEBAR_WIDTH = 232.dp
private val SERVER_RAIL_WIDTH = 64.dp
private val MEMBERS_COLUMN_WIDTH = 220.dp
private val RAIL_ICON = 44.dp

@Composable
fun twoPane(shell: Shell): Boolean = LocalConfiguration.current.screenWidthDp >= TWO_PANE_MIN_WIDTH && shell.servers.isNotEmpty()

@Composable
fun membersColumn(shell: Shell): Boolean = twoPane(shell) && LocalConfiguration.current.screenWidthDp >= MEMBERS_COLUMN_MIN_WIDTH

@Composable
fun ServerTab(shell: Shell) {
    if (!twoPane(shell)) return ServerScreen(shell)
    val c = colors
    Row(Modifier.fillMaxSize().background(c.bg)) {
        ServerRail(shell)
        Box(Modifier.width(SIDEBAR_WIDTH).fillMaxHeight().drawBehind { drawLine(c.border, Offset(size.width, 0f), Offset(size.width, size.height), 1.dp.toPx()) }) {
            ServerScreen(shell)
        }
        Box(Modifier.weight(1f).fillMaxHeight()) { ChannelPane(shell) }
        if (membersColumn(shell)) {
            Box(Modifier.width(MEMBERS_COLUMN_WIDTH).fillMaxHeight().drawBehind { drawLine(c.border, Offset.Zero, Offset(0f, size.height), 1.dp.toPx()) }) {
                MembersColumn(shell)
            }
        }
    }
}

fun openChannel(shell: Shell, connection: ServerConnection): Channel? =
    connection.channels.firstOrNull { it.id == (shell.channelId ?: shell.lastChannel()) } ?: connection.channels.firstOrNull { it.kind != "voice" }

@Composable
private fun ChannelPane(shell: Shell) {
    val connection = shell.connection ?: return
    val channel = openChannel(shell, connection)
    if (channel != null) return ChannelScreen(shell, connection, channel)
    if (connection.status == ConnectionStatus.Ready) {
        Box(Modifier.fillMaxSize().padding(space(8)), contentAlignment = Alignment.Center) {
            Txt("No channels to read here yet.", colors.muted, 15.sp, align = TextAlign.Center)
        }
    }
}

@Composable
fun ServerRail(shell: Shell) {
    val c = colors
    Column(
        Modifier.width(SERVER_RAIL_WIDTH).fillMaxHeight().padding(WindowInsets.statusBars.asPaddingValues()).padding(bottom = Bar.space())
            .drawBehind { drawLine(c.border, Offset(size.width, 0f), Offset(size.width, size.height), 1.dp.toPx()) },
    ) {
        Column(
            Modifier.weight(1f).fillMaxWidth().verticalScroll(rememberScrollState()).padding(vertical = space(3)),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(space(2)),
        ) { for (server in shell.servers) RailServer(shell, server) }
        Box(
            Modifier.padding(vertical = space(3)).align(Alignment.CenterHorizontally).size(RAIL_ICON).clip(CircleShape).background(c.surface)
                .semantics { contentDescription = "Add a server" }.clickable(role = Role.Button) { shell.addServerOpen = true },
            contentAlignment = Alignment.Center,
        ) { IconView(Icon.Plus, 20.dp, c.text) }
    }
}

@Composable
private fun RailServer(shell: Shell, server: JoinedServer) {
    val current = server.host == shell.activeHost
    val connection = shell.connections[server.host]
    val ids = connection?.channels.orEmpty().map { it.id }.toSet()
    val count = listOfNotNull(connection?.unread, connection?.threadUnreadIn).sumOf { m -> m.filterKeys { it in ids }.values.sum() }
    val mentions = connection?.mentions.orEmpty().filterKeys { it in ids }.values.sum()
    Box(
        Modifier.semantics { contentDescription = server.name.ifEmpty { server.host }; selected = current }
            .clickable(role = Role.Tab) { shell.select(server.host) },
    ) {
        ServerIcon(RAIL_ICON, Modifier.alpha(if (current) 1f else 0.5f))
        Box(Modifier.align(Alignment.BottomEnd).offset(4.dp, 4.dp)) { UnreadPill(count, mentions) }
    }
}

@Composable
fun UnreadPill(count: Int, mentions: Int = 0) {
    if (count <= 0 && mentions <= 0) return
    val c = colors
    val shown = if (mentions > 0) mentions else count
    val capped = if (shown > 9) "9+" else "$shown"
    val label = if (mentions > 0) (if (mentions == 1) "1 mention" else "$mentions mentions") else "$count unread"
    Box(
        Modifier.height(20.dp).widthIn(min = 20.dp).clip(RoundedCornerShape(Radius.full)).background(c.accent).semantics { contentDescription = label }
            .padding(horizontal = 6.dp),
        contentAlignment = Alignment.Center,
    ) {
        Txt(if (mentions > 0) "@$capped" else capped, c.onAccent, 12.sp, weight = FontWeight.W700, oneLine = true)
    }
}
