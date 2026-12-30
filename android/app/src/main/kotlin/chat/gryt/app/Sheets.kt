package chat.gryt.app

import androidx.compose.ui.input.pointer.util.addPointerInputChange
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.runtime.derivedStateOf
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.animation.core.EaseOut
import android.content.ClipboardManager
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.snap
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
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.semantics.Role
import chat.gryt.core.tr
import chat.gryt.core.trf
import org.json.JSONObject

val Scrim = Color(0, 0, 0, 153)

@Composable
fun ServerSwitcher(shell: Shell) {
    val c = colors
    // Where a finger pushing it back in has it.
    var held by remember { mutableStateOf<Float?>(null) }
    val out = animateFloatAsState(if (shell.switcherOpen) held ?: 1f else shell.switcherPull, if (held != null || shell.switcherPull > 0f) snap() else tween(250, easing = EaseOut), label = tr("drawer"))
    val there by remember { derivedStateOf { out.value > 0f } }
    if (!there) return
    val push = Modifier.pointerInput(Unit) {
        val speed = VelocityTracker()
        val reach = size.width * DRAWER
        detectHorizontalDragGestures(
            onDragStart = { speed.resetTracking(); held = out.value },
            onDragEnd = {
                if (leaves((1 - (held ?: 1f)) * reach, -speed.calculateVelocity().x, reach)) shell.switcherOpen = false
                held = null
            },
            onDragCancel = { held = null },
        ) { change, dx ->
            speed.addPointerInputChange(change)
            held = ((held ?: 1f) + dx / reach).coerceIn(0f, 1f)
        }
    }
    BoxWithConstraints(Modifier.fillMaxSize().behindLift(shell).then(if (shell.switcherOpen) push else Modifier)) {
        val width = maxWidth * DRAWER
        Box(
            Modifier.fillMaxSize().graphicsLayer { alpha = out.value }.background(Scrim)
                .clickable(remember { MutableInteractionSource() }, null) { shell.switcherOpen = false },
        )
        Column(
            Modifier.width(width).fillMaxHeight().graphicsLayer { translationX = -(1 - out.value) * width.toPx() }
                .background(c.surface).drawBehind { drawLine(c.border, Offset(size.width, 0f), Offset(size.width, size.height), 1.dp.toPx()) }
                .clickable(remember { MutableInteractionSource() }, null) {}
                .padding(WindowInsets.systemBars.asPaddingValues()),
        ) {
            Column(
                Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(start = space(3), end = space(3), top = space(4)),
                verticalArrangement = Arrangement.spacedBy(space(1)),
            ) {
                Txt(tr("Your servers"), c.text, 22.sp, Modifier.padding(start = space(2), end = space(2), bottom = space(3)), weight = FontWeight.W800)
                for (server in shell.servers) {
                    ServerRow(shell, server) { shell.heldServer = HeldServer(server, it) }
                }
            }
            Column(Modifier.padding(start = space(3), end = space(3), bottom = space(2))) {
                Box(Modifier.padding(bottom = space(2)).fillMaxWidth().height(1.dp).background(c.border))
                Row(
                    Modifier.fillMaxWidth().clip(RoundedCornerShape(Radius.md)).clickable {
                        shell.switcherOpen = false
                        shell.addServerOpen = true
                    }.padding(vertical = space(3), horizontal = space(2)),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(space(3)),
                ) {
                    IconView(Icon.Plus, 22.dp, c.text)
                    Txt(tr("Add a server"), c.text, 16.sp, weight = FontWeight.W500)
                }
            }
        }
    }
}

class HeldServer(val server: JoinedServer, val bounds: Rect)

@Composable
private fun ServerRow(shell: Shell, server: JoinedServer, hold: ((Rect) -> Unit)? = null) {
    val c = colors
    val active = server.host == shell.activeHost
    val bounds = remember { arrayOf(Rect.Zero) }
    Row(
        Modifier.fillMaxWidth().onGloballyPositioned { bounds[0] = it.boundsInRoot() }.clip(RoundedCornerShape(Radius.lg)).background(if (active) c.surfaceHover else Color.Transparent)
            .then(if (hold != null) Modifier.onHold(server.host) { hold(bounds[0]) } else Modifier)
            .clickable(role = Role.Button) {
                shell.select(server.host)
                shell.switcherOpen = false
            }.padding(space(2)),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(space(3)),
    ) {
        ServerIcon(shell, server, 48.dp, if (active) Modifier.border(2.dp, c.text, RoundedCornerShape(Radius.md)) else Modifier)
        Column(Modifier.weight(1f)) {
            Txt(server.name.ifEmpty { server.host }, c.text, 17.sp, weight = FontWeight.W700, oneLine = true)
            Txt(server.host, c.muted, 14.sp, oneLine = true)
        }
        shell.connections[server.host]?.let { k ->
            UnreadPill(k.unread.values.sum() + k.threadUnreadIn.values.sum(), k.mentions.values.sum())
        }
    }
}

@Composable
fun ServerHoldMenu(shell: Shell, held: HeldServer) {
    val at = shell.servers.indexOfFirst { it.host == held.server.host }
    val moves = listOfNotNull(
        Action(tr("Move up"), Icon.ArrowUpBold) { shell.moveServer(at, at - 1) }.takeIf { at > 0 },
        Action(tr("Move down"), Icon.ArrowDownBold) { shell.moveServer(at, at + 1) }.takeIf { at in 0 until shell.servers.lastIndex },
    )
    val actions = serverActions(shell, held.server)
    HoldLift(held.bounds, actions.dropLast(1) + moves + actions.takeLast(1), { shell.heldServer = null }) {
        Box(Modifier.background(colors.surface, RoundedCornerShape(Radius.lg))) { ServerRow(shell, held.server) }
    }
}

fun serverMenu(shell: Shell, server: JoinedServer) {
    shell.sheet = Sheet(server.name.ifEmpty { server.host }, server.host, serverActions(shell, server).map { SheetOption(it.label, destructive = it.danger, run = it.run) })
}

// What you can do with a server, under its name and when you hold it in the list.
private fun serverActions(shell: Shell, server: JoinedServer): List<Action> {
    val name = server.name.ifEmpty { server.host }
    val connection = shell.connections[server.host]
    val here = server.host == shell.activeHost
    val pages = if (here) pagesFor(connection?.rights.orEmpty()).map { it.second } else emptyList()
    val open = connection?.overview?.takeIf { it.join == "open" }
    return listOfNotNull(
        if (AdminPage.Invites in pages) Action(tr("Invite people"), Icon.UserPlusFill) { shell.openSettings(AdminPage.Invites) } else open?.let { Action(tr("Copy invite link"), Icon.LinkFill) { shell.copyInvite(it.link) } },
        Action(tr("Copy address"), Icon.CopyFill) { shell.copyAddress(server.host) },
        Action(tr("Notifications"), Icon.BellFill) { pickServerLevel(shell, server) },
        connection?.let { k -> Action(if (k.hideMuted) tr("Show muted channels") else tr("Hide muted channels"), Icon.BellSlashFill) { k.ask(JSONObject(mapOf("type" to "hide_muted", "on" to !k.hideMuted))) } },
        connection?.takeIf { it.waiting > 0 }?.let { k -> Action(tr("Mark as read"), Icon.CheckCircleFill) { k.markRead() } },
        if (here && connection?.managesChannels == true) Action(tr("Create channel"), Icon.HashBold) {
            shell.switcherOpen = false
            shell.channelEditing = ChannelEditing()
        } else null,
        if (pages.isNotEmpty()) Action(tr("Server settings"), Icon.GearSixFill) { shell.openSettings() } else null,
        Action(trf("Leave {name}", "name" to name), Icon.DoorOpenFill, danger = true) {
            shell.sheet = Sheet(
                trf("Leave {name}?", "name" to name),
                trf("{host}\n\nIt goes off your list. You will need an invite to come back, unless the server lets anyone join.", "host" to server.host),
                listOf(SheetOption(tr("Leave"), destructive = true) {
                    shell.leave(server.host)
                    shell.switcherOpen = false
                }),
            )
        },
    )
}

@Composable
fun ActionSheet(shell: Shell, sheet: Sheet) {
    val c = colors
    BottomSheet({ shell.dismissSheet() }) {
        Column(
            Modifier.fillMaxWidth().drawBehind { drawLine(c.border, Offset(0f, size.height), Offset(size.width, size.height), 1.dp.toPx()) }
                .padding(horizontal = space(4), vertical = space(3)),
            verticalArrangement = Arrangement.spacedBy(space(1)),
        ) {
            Txt(sheet.title, c.text, 16.sp, weight = FontWeight.W700)
            sheet.message?.let { Txt(it, c.muted, 13.5.sp, lineHeight = 19.sp) }
        }
        sheet.options.forEachIndexed { i, option ->
            Box(
                Modifier.fillMaxWidth().drawBehind { if (i > 0) drawLine(c.border, Offset.Zero, Offset(size.width, 0f), 1.dp.toPx()) }
                    .clickable {
                        shell.sheet = null
                        option.run()
                    }.padding(space(4)),
            ) {
                Txt(option.label, if (option.destructive) c.dangerText else c.text, 16.sp, weight = if (option.destructive) FontWeight.W600 else FontWeight.W500)
            }
        }
        Box(
            Modifier.fillMaxWidth().drawBehind { drawLine(c.border, Offset.Zero, Offset(size.width, 0f), 1.dp.toPx()) }.clickable { shell.dismissSheet() }.padding(space(4)),
        ) { Txt(tr("Cancel"), c.muted, 16.sp, weight = FontWeight.W600) }
    }
}

@Composable
fun AddServerSheet(shell: Shell) {
    val c = colors
    val context = LocalContext.current
    var input by remember { mutableStateOf("") }
    var focused by remember { mutableStateOf(false) }
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { focus.requestFocus() }
    DisposableEffect(Unit) { onDispose { shell.stopLooking() } }
    BottomSheet({ shell.addServerOpen = false }) {
        Column(Modifier.padding(SheetPadding), verticalArrangement = Arrangement.spacedBy(space(3.5f))) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Txt(tr("Add a server"), c.text, 21.sp, Modifier.weight(1f), weight = FontWeight.W700)
                Box(Modifier.size(34.dp).clickable { shell.addServerOpen = false }, contentAlignment = Alignment.Center) {
                    IconView(Icon.XBold, 18.dp, c.muted)
                }
            }
            val field = RoundedCornerShape(Radius.md)
            BasicTextField(
                input,
                { input = it },
                Modifier.fillMaxWidth().heightIn(min = 40.dp).focusRequester(focus).onFocusChanged { focused = it.isFocused }
                    .clip(field).background(c.surface).border(1.dp, if (focused) c.accent else c.border, field),
                textStyle = TextStyle(color = c.text, fontSize = 14.sp, fontFamily = Atkinson),
                singleLine = true,
                cursorBrush = SolidColor(c.accent),
                keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Uri, imeAction = ImeAction.Go),
                keyboardActions = KeyboardActions(onGo = { shell.add(input) }),
                decorationBox = { inner ->
                    Box(Modifier.padding(horizontal = 14.dp, vertical = 10.dp), contentAlignment = Alignment.CenterStart) {
                        if (input.isEmpty()) Txt(tr("Invite link or address"), c.muted, 14.sp)
                        inner()
                    }
                },
            )
            if (input.isBlank()) {
                Row(
                    Modifier.height(32.dp).clip(RoundedCornerShape(Radius.full)).border(1.dp, c.border, RoundedCornerShape(Radius.full))
                        .clickable {
                            val clip = context.getSystemService(ClipboardManager::class.java).primaryClip
                            val text = clip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(context)?.toString()
                            if (text.isNullOrBlank()) shell.show(tr("Nothing to paste. Copy an invite link first.")) else input = text.trim()
                        }.padding(horizontal = space(3)),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    IconView(Icon.ClipboardText, 15.dp, c.muted)
                    Txt(tr("Paste invite link"), c.text, 13.5.sp)
                }
            } else {
                GrytButton(tr("Add this server"), modifier = Modifier.fillMaxWidth()) { shell.add(input) }
            }
            shell.lanError?.let { reason ->
                Column(
                    Modifier.fillMaxWidth().clip(field).border(1.dp, c.border, field).padding(14.dp),
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    Txt(tr("Gryt couldn't look on this network"), c.text, 14.sp, weight = FontWeight.W600)
                    Txt(reason, c.muted, 12.5.sp)
                }
            }
            shell.lanServers.forEach { found ->
                val added = shell.servers.any { it.host == found.addr }
                Row(
                    Modifier.fillMaxWidth().heightIn(min = 40.dp).alpha(if (added) 0.5f else 1f).clip(field).border(1.dp, c.border, field)
                        .clickable { if (added) shell.show(trf("{name} is already in your list", "name" to found.name)) else input = found.addr }.padding(horizontal = 14.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Txt(found.name, c.text, 14.sp, Modifier.weight(1f), weight = FontWeight.W600)
                    Txt(if (added) trf("{addr} · already added", "addr" to found.addr) else found.addr, c.muted, 12.sp)
                }
            }
            if (shell.looking && shell.lanServers.isEmpty()) {
                Txt(tr("Looking…"), c.muted, 13.5.sp)
            } else if (!shell.looking && shell.lanError == null) {
                if (shell.lanNothing && shell.lanServers.isEmpty()) {
                    Txt(tr("Nothing found. A server only shows up here if it is discoverable."), c.muted, 13.5.sp)
                }
                Row(
                    Modifier.height(32.dp).clip(RoundedCornerShape(Radius.full)).border(1.dp, c.border, RoundedCornerShape(Radius.full))
                        .clickable { shell.lookOnNetwork() }.padding(horizontal = space(3)),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Txt(if (shell.lanNothing) tr("Look again") else tr("Look on this network"), c.text, 13.5.sp)
                }
            }
        }
    }
}

@Composable
fun Welcome(shell: Shell) {
    val c = colors
    BottomSheet({ shell.completeWelcome() }) {
        Column(Modifier.padding(SheetPadding)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(space(3))) {
                Avatar(44.dp, picture = shell.owl("Sivert"))
                Column {
                    Txt("Sivert", c.text, 14.sp, weight = FontWeight.W600)
                    Txt(tr("Maintains Gryt"), c.muted, 12.sp)
                }
            }
            Column(
                Modifier.padding(top = space(4)).fillMaxWidth().clip(RoundedCornerShape(Radius.md)).background(c.surfaceRaised).padding(space(4)),
                verticalArrangement = Arrangement.spacedBy(space(3)),
            ) {
                Txt(tr("Hey there! 👋 Welcome to Gryt!"), c.text, 14.sp)
                Txt(tr("I’m really glad you’re here, and that you decided to give it a go. It’s all built by me, a senior product engineer from Norway 🇳🇴"), c.text, 14.sp)
                Txt(tr("It’s just me keeping it running, so some things are still a bit rough around the edges. If something breaks, please tell me. There’s a Give feedback button in settings."), c.text, 14.sp)
                Txt(tr("Enjoy Gryt! 😊"), c.text, 14.sp)
            }
            GrytButton(tr("Get started"), modifier = Modifier.padding(top = space(4)).fillMaxWidth(), size = ButtonSize.Medium) { shell.completeWelcome() }
        }
    }
}
