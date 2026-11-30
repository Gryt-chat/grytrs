package chat.gryt.app

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBars
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

@Composable
fun MessagesScreen(shell: Shell) {
    val c = colors
    Column(Modifier.fillMaxSize().background(c.bg).padding(WindowInsets.statusBars.asPaddingValues())) {
        Row(
            Modifier.fillMaxWidth().padding(start = space(4), end = space(4), top = space(2), bottom = space(3)),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Txt("Messages", c.text, 28.sp, Modifier.weight(1f), weight = FontWeight.W700)
            if (shell.server != null) {
                GrytButton("New", size = ButtonSize.Small, icon = { IconView(Icon.Plus, 15.dp, c.onAccent) }) { shell.show("New messages aren’t in this build yet") }
            }
        }
        Txt("No conversations yet. Start one with New, or from somebody in a member list.", c.muted, 14.sp, Modifier.padding(space(4)))
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun SearchScreen(shell: Shell) {
    val c = colors
    val nothing = shell.servers.isEmpty()
    val count = shell.servers.size
    val hint = when {
        nothing -> "Join a server and this will search across every one of them."
        count == 1 -> "When it lands it will search your server."
        else -> "When it lands it will search all $count of your servers at once."
    }
    Column(
        Modifier.fillMaxSize().background(c.bg).padding(WindowInsets.statusBars.asPaddingValues()).padding(horizontal = space(6)),
        verticalArrangement = Arrangement.spacedBy(space(3), Alignment.CenterVertically),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        IconView(Icon.MagnifyingGlassBold, 40.dp, c.muted)
        Txt(if (nothing) "Nothing to search yet" else "Search is not built yet", c.text, 17.sp, weight = FontWeight.W600)
        Txt(hint, c.muted, 14.sp, lineHeight = 20.sp, align = TextAlign.Center)
        if (!nothing) {
            FlowRow(
                Modifier.fillMaxWidth().padding(top = space(2)),
                horizontalArrangement = Arrangement.spacedBy(space(2), Alignment.CenterHorizontally),
                verticalArrangement = Arrangement.spacedBy(space(2)),
            ) {
                repeat(count) { ServerIcon(28.dp) }
            }
        }
    }
}

@Composable
fun YouScreen(shell: Shell) {
    val c = colors
    Column(
        Modifier.fillMaxSize().background(c.bg),
        verticalArrangement = Arrangement.spacedBy(space(3), Alignment.CenterVertically),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Avatar(64.dp)
        Txt(shell.nickname ?: "Gryt", c.text, 22.sp, weight = FontWeight.W700)
    }
}
