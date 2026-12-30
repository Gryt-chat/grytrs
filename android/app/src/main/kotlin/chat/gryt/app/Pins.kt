package chat.gryt.app

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.blur
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.gryt.core.tr
import chat.gryt.core.trn

private val BUBBLE = PathParser().parsePathString(Icon.ChatTeardropText.path).toPath()
private val PIN = PathParser().parsePathString(Icon.PushPinFill.path).toPath()

@Composable
fun PinnedMessagesIcon(size: Dp, color: Color) {
    Canvas(Modifier.size(size).graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }) {
        scale(this.size.width / 256f, pivot = Offset.Zero) {
            drawPath(BUBBLE, color)
            drawCircle(Color.Black, 80f, Offset(200f, 58f), blendMode = BlendMode.Clear)
            translate(140f, -2f) { scale(0.47f, pivot = Offset.Zero) { drawPath(PIN, color) } }
        }
    }
}

@Composable
fun PinsSheet(connection: ServerConnection, conversation: String, onClose: () -> Unit, onPick: (String) -> Unit) {
    val c = colors
    val items = connection.pins[conversation]
    val names = connection.members.associate { it.id to it.name }
    BottomSheet(onClose, 0.6f) {
        Txt(tr("Pinned messages"), c.text, 16.sp, Modifier.padding(horizontal = space(4), vertical = space(2)), weight = FontWeight.W700)
        if (items.isNullOrEmpty()) {
            Txt(
                if (items == null) tr("Loading…") else tr("Nothing pinned yet. Hold a message and pick Pin."), c.muted, 15.sp,
                Modifier.fillMaxWidth().padding(top = space(6)), align = TextAlign.Center,
            )
        }
        LazyColumn(Modifier.fillMaxWidth().padding(horizontal = space(2)), contentPadding = PaddingValues(bottom = space(6))) {
            items(items.orEmpty(), key = { it.id }) { item ->
                Column(
                    Modifier.fillMaxWidth().clip(RoundedCornerShape(Radius.md)).clickable(role = Role.Button) { onClose(); onPick(item.id) }
                        .padding(space(2)),
                ) {
                    Txt(names[item.sender] ?: item.name.ifEmpty { tr("Someone") }, c.text, 14.sp, weight = FontWeight.W600)
                    Txt(item.text.ifEmpty { if (item.sealed) tr("Encrypted message") else if (item.files.isNotEmpty()) tr("Attachment") else "" }, c.text, 15.sp, maxLines = 3)
                }
            }
        }
    }
}

class Held(val message: ChatMessage, val anchorY: Float, val bounds: Rect? = null, val place: MessagePlace? = null)

// The menu for a held message: lifted out of a blurred chat in Bubbles, a plain list in the other layouts.
@Composable
fun HeldMenu(shell: Shell, connection: ServerConnection, held: Held, channel: Boolean) = DmThemed(shell) {
    val close = { shell.held = null }
    val actions = messageActions(shell, LocalContext.current, connection, held.message, channel) { shell.sheet = it }
    if (held.bounds != null && held.place != null) DmHoldMenu(shell, connection, held, held.bounds, held.place, actions, close)
    else MessageActions(connection, held, shell.picture(connection, held.message.sender), actions, emoji = { shell.image(connection.emojiPicture(it)) }, onClose = close)
}

// Under the lifted bubble the chat goes out of focus.
fun Modifier.behindHeld(shell: Shell) = if (shell.held?.bounds != null) blur(32.dp) else this

@Composable
private fun HeldPreview(message: ChatMessage, picture: ImageBitmap?) {
    val c = colors
    val system = message.sender == "system"
    Row(horizontalArrangement = Arrangement.spacedBy(space(3))) {
        Avatar(36.dp, picture = picture)
        Column(Modifier.weight(1f)) {
            Txt(if (system) tr("System") else message.name, c.text, 15.sp, weight = FontWeight.W700)
            if (message.text.isNotEmpty()) Txt(message.text.replace(MENTION, "$1"), c.text, 15.sp, lineHeight = 21.sp, maxLines = 4)
        }
    }
}

data class Action(val label: String, val icon: Icon, val danger: Boolean = false, val run: () -> Unit)

fun canReact(connection: ServerConnection, m: ChatMessage) = m.sender != "system" && connection.acknowledged(m.id) && connection.may(m.conversation, "add_reactions") && connection.quickReactions.isNotEmpty()

fun reportOf(connection: ServerConnection, m: ChatMessage): (() -> Unit)? {
    val may = m.sender != "system" && m.sender != connection.me && connection.acknowledged(m.id) && connection.may(m.conversation, "report_messages")
    return if (may && (m.conversation !in connection.dms || connection.mlsReports)) { { connection.report(m.conversation, m) } } else null
}

fun messageActions(shell: Shell, context: Context, connection: ServerConnection, m: ChatMessage, channel: Boolean, ask: (Sheet) -> Unit): List<Action> {
    val conversation = m.conversation
    val pinned = connection.pins[conversation].orEmpty().any { it.id == m.id }
    val ours = m.sender != "system" && connection.acknowledged(m.id)
    val mine = m.sender == connection.me
    val mls = conversation in connection.dms
    val may = { p: String -> connection.may(conversation, p) }
    val open = connection.thread.takeIf { channel }
    val key = open?.let { "$conversation/${it.summary.threadId}" } ?: connection.chain?.key ?: conversation
    val root = m.id == open?.root?.id
    val thread = connection.threads[m.id].takeIf { channel && open == null }
    val replies = thread?.replies ?: 0
    val delete = { connection.delete(conversation, m.id) }
    val pictures = connection.opened(m.files, shell.sealedDir).filter { it.state == "image" }
    return listOfNotNull(
        Action(tr("Reply"), Icon.ArrowBendUpLeftBold) { connection.replying[key] = m }.takeIf { !root && canReplyTo(m) && connection.dmStates[m.id] == null && may("send_messages") },
        if (open != null) null else connection.threadAction(m) ?: Action(tr("Start thread"), Icon.ChatsTeardropFill) { connection.startThread(m) }.takeIf { channel && connection.chain == null && ours && may("send_messages") },
        Action(tr("Copy text"), Icon.Copy) {
            context.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText(tr("Message"), m.text))
        }.takeIf { m.text.isNotEmpty() },
        pictures.singleOrNull()?.let { Action(tr("Copy image"), Icon.ImageFill) { shell.copyPicture(context, it) } },
        Action(if (pictures.size == 1) tr("Save image") else trn(pictures.size, "Save {count} image", "Save {count} images"), Icon.DownloadSimpleFill) { shell.savePictures(context, pictures) }.takeIf { pictures.isNotEmpty() },
        Action(if (pinned) tr("Unpin") else tr("Pin"), if (pinned) Icon.PushPinSlashFill else Icon.PushPin) { connection.pin(conversation, m.id, !pinned) }.takeIf { ours && if (channel) may("manage_messages") else !mls },
        Action(tr("Edit"), Icon.PencilSimpleFill) { connection.replying.remove(key); connection.editing[key] = m }.takeIf { ours && mine && m.text.isNotBlank() && !m.sealed && may("edit_own_messages") },
        reportOf(connection, m)?.let { Action(tr("Report"), Icon.FlagFill, danger = true, it) },
        Action(tr("Delete"), Icon.TrashSimpleFill, danger = true) {
            if (replies == 0) delete()
            else ask(Sheet(tr("Delete message?"), trn(replies, "This deletes the message and the {count} reply in its thread. You can’t undo it.", "This deletes the message and the {count} replies in its thread. You can’t undo it."), listOf(SheetOption(tr("Delete"), destructive = true, run = delete))))
        }.takeIf { !root && ours && mine && may("delete_own_messages") },
    )
}

@Composable
fun MessageActions(connection: ServerConnection, held: Held, picture: ImageBitmap?, actions: List<Action>, emoji: @Composable (String) -> ImageBitmap? = { null }, onClose: () -> Unit) {
    val c = colors
    val m = held.message
    val react = canReact(connection, m)
    BackHandler(onBack = onClose)
    BoxWithConstraints(Modifier.fillMaxSize().background(Color(5, 6, 10, 158)).clickable(remember { MutableInteractionSource() }, null, onClick = onClose)) {
        val stack = 120.dp + 50.dp * actions.size + 20.dp + if (react) 58.dp else 0.dp
        val inset = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding() + 8.dp
        val anchor = with(LocalDensity.current) { held.anchorY.toDp() }
        val top = maxOf(48.dp, minOf(anchor - 90.dp, maxHeight - inset - stack))
        Column(
            Modifier.offset(y = top).padding(horizontal = space(4)).fillMaxWidth().clickable(remember { MutableInteractionSource() }, null) {},
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            if (react) QuickReactions(connection.quickReactions, more = { onClose(); connection.pickEmoji(m) }, emoji = emoji) { onClose(); connection.react(m, it, record = true) }
            Box(Modifier.fillMaxWidth().clip(RoundedCornerShape(18.dp)).background(c.surface).border(1.dp, c.border, RoundedCornerShape(18.dp)).padding(space(3))) {
                HeldPreview(held.message, picture)
            }
            Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(Radius.lg)).background(c.surfaceRaised).border(1.dp, c.border, RoundedCornerShape(Radius.lg))) {
                actions.forEachIndexed { i, (label, icon, danger, run) ->
                    if (i > 0) Box(Modifier.fillMaxWidth().size(0.dp, 1.dp).background(c.border))
                    Row(
                        Modifier.fillMaxWidth().heightIn(min = 50.dp).clickable(role = Role.Button) { onClose(); run() }.padding(horizontal = space(4)),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(space(3)),
                    ) {
                        IconView(icon, 19.dp, if (danger) c.dangerText else c.muted)
                        Txt(label, if (danger) c.dangerText else c.text, 16.sp)
                    }
                }
            }
        }
    }
}
