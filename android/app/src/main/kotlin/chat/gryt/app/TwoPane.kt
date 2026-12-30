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
import androidx.compose.foundation.layout.absoluteOffset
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
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Dp
import androidx.window.layout.FoldingFeature
import androidx.window.layout.WindowInfoTracker
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.gryt.core.tr
import chat.gryt.core.trf
import chat.gryt.core.trn

private const val TWO_PANE_MIN_WIDTH = 640
private const val MEMBERS_COLUMN_MIN_WIDTH = 1100
private val SIDEBAR_WIDTH = 232.dp
private val SERVER_RAIL_WIDTH = 64.dp
private val MEMBERS_COLUMN_WIDTH = 220.dp
private val RAIL_ICON = 44.dp

internal data class PaneSpace(val start: Int, val end: Int, val left: Int = 0, val gap: Int = 0)

internal fun paneSpace(size: Int, first: Int, last: Int, split: Boolean, minSide: Int): PaneSpace {
    if (first <= 0 || last < first || last >= size) return PaneSpace(0, size)
    if (split && first >= minSide && size - last >= minSide) return PaneSpace(0, size, first, last - first)
    return if (first >= size - last) PaneSpace(0, first) else PaneSpace(last, size)
}

private data class PaneMetrics(val width: Dp, val left: Dp, val gap: Dp)
private val LocalPanes = compositionLocalOf<PaneMetrics?> { null }

@Composable
fun FoldLayout(activity: android.app.Activity, shell: Shell) {
    val updates = remember(activity) { WindowInfoTracker.getOrCreate(activity).windowLayoutInfo(activity) }
    val state by updates.collectAsState(initial = null)
    val fold = state?.displayFeatures?.filterIsInstance<FoldingFeature>()?.firstOrNull {
        it.isSeparating || it.occlusionType == FoldingFeature.OcclusionType.FULL
    }
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val width = constraints.maxWidth
        val height = constraints.maxHeight
        val vertical = fold?.orientation == FoldingFeature.Orientation.VERTICAL
        val bounds = fold?.bounds
        val panes = with(LocalDensity.current) {
            val axis = if (vertical) width else height
            val first = if (vertical) bounds?.left else bounds?.top
            val last = if (vertical) bounds?.right else bounds?.bottom
            val split = vertical && shell.tab == Tab.Server && shell.servers.isNotEmpty() && !shell.settingsOpen && shell.openDm == null
            val space = paneSpace(axis, first ?: 0, last ?: 0, split, 320.dp.roundToPx())
            val x = if (vertical) space.start else 0
            val y = if (vertical) 0 else space.start
            val w = if (vertical) space.end - x else width
            val h = if (vertical) height else space.end - y
            val metrics = PaneMetrics(w.toDp(), space.left.toDp(), space.gap.toDp())
            val frame = Modifier.absoluteOffset(x.toDp(), y.toDp()).size(w.toDp(), h.toDp())
            metrics to frame
        }
        Box(panes.second) {
            CompositionLocalProvider(LocalPanes provides panes.first) { ShellView(shell) }
        }
    }
}

@Composable
internal fun paneWidth() = LocalPanes.current?.width ?: LocalConfiguration.current.screenWidthDp.dp

@Composable
fun twoPane(shell: Shell): Boolean = (paneWidth() >= TWO_PANE_MIN_WIDTH.dp || (LocalPanes.current?.left ?: 0.dp) > 0.dp) && shell.servers.isNotEmpty()

@Composable
fun membersColumn(shell: Shell): Boolean = twoPane(shell) && paneWidth() >= MEMBERS_COLUMN_MIN_WIDTH.dp && LocalPanes.current?.left == 0.dp

@Composable
internal fun navigationWidth(): Dp? = LocalPanes.current?.left?.takeIf { it > 0.dp }

@Composable
fun ServerTab(shell: Shell) {
    if (!twoPane(shell)) return ServerScreen(shell)
    val c = colors
    Row(Modifier.fillMaxSize().background(c.bg)) {
        val metrics = LocalPanes.current
        val sidebar = metrics?.left?.takeIf { it > 0.dp }?.minus(SERVER_RAIL_WIDTH) ?: SIDEBAR_WIDTH
        ServerRail(shell)
        Box(Modifier.width(sidebar).fillMaxHeight().drawBehind { drawLine(c.border, Offset(size.width, 0f), Offset(size.width, size.height), 1.dp.toPx()) }) {
            ServerScreen(shell)
        }
        Box(Modifier.width(metrics?.gap ?: 0.dp))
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
    val chain = openChain(connection, channel?.id)
    if (channel != null) return Box {
        ChannelScreen(shell, connection, channel)
        chain?.let { ThreadScreen(shell, connection, channel, it, true) }
        connection.thread?.let { ThreadScreen(shell, connection, channel, it, true) }
    }
    if (connection.status == ConnectionStatus.Ready) {
        Box(Modifier.fillMaxSize().padding(space(8)), contentAlignment = Alignment.Center) {
            Txt(tr("No channels to read here yet."), colors.muted, 15.sp, align = TextAlign.Center)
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
                .semantics { contentDescription = tr("Add a server") }.clickable(role = Role.Button) { shell.addServerOpen = true },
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
        ServerIcon(shell, server, RAIL_ICON, Modifier.alpha(if (current) 1f else 0.5f))
        Box(Modifier.align(Alignment.BottomEnd).offset(4.dp, 4.dp)) { UnreadPill(count, mentions) }
    }
}

@Composable
fun UnreadPill(count: Int, mentions: Int = 0) {
    if (count <= 0 && mentions <= 0) return
    val c = colors
    val shown = if (mentions > 0) mentions else count
    val capped = if (shown > 9) "9+" else "$shown"
    val label = if (mentions > 0) (trn(mentions, "{count} mention", "{count} mentions")) else trn(count, "{count} unread", "{count} unread")
    Box(
        Modifier.height(20.dp).widthIn(min = 20.dp).clip(RoundedCornerShape(Radius.full)).background(c.accent).semantics { contentDescription = label }
            .padding(horizontal = 6.dp),
        contentAlignment = Alignment.Center,
    ) {
        Txt(if (mentions > 0) "@$capped" else capped, c.onAccent, 12.sp, weight = FontWeight.W700, oneLine = true)
    }
}
