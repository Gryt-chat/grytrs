package chat.gryt.app

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

@Composable
fun ThemeScreen(shell: Shell) {
    val c = colors
    val active = shell.themeId ?: "preset:gryt"
    var open by remember { mutableStateOf(emptySet<String>()) }
    LaunchedEffect(shell.themePresets) {
        if (open.isEmpty()) shell.themePresets.firstOrNull { g -> g.themes.any { it.id == active } }?.let { open = setOf(it.name) }
    }
    Column(Modifier.fillMaxSize().background(c.bg)) {
        YouHeader("Theme") { shell.youPage = null }
        Column(Modifier.verticalScroll(rememberScrollState()).padding(space(4)), verticalArrangement = Arrangement.spacedBy(space(4))) {
            Txt("Every palette Gryt ships. Pick one to use it right away.", c.muted, 15.sp, lineHeight = 21.sp)
            shell.themePresets.forEach { group ->
                val shown = group.name in open
                Column(verticalArrangement = Arrangement.spacedBy(space(1))) {
                    CollectionLabel(group, shown) { open = if (shown) open - group.name else open + group.name }
                    if (shown) group.themes.forEach { entry -> ThemeRow(entry, entry.id == active) { shell.pickTheme(entry.id) } }
                }
            }
            Spacer(Modifier.height(Bar.space()))
        }
    }
}

@Composable
private fun CollectionLabel(group: ThemeCollection, open: Boolean, onClick: () -> Unit) {
    val c = colors
    Row(
        Modifier.fillMaxWidth().semantics(mergeDescendants = true) { stateDescription = if (open) "Open" else "Closed" }
            .clickable(role = Role.Button, onClick = onClick).padding(vertical = 10.dp),
        horizontalArrangement = Arrangement.spacedBy(space(2)),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(1.dp)) {
            Txt(group.name, c.text, 15.sp, weight = FontWeight.W600)
            Txt(group.note, c.muted, 12.sp, oneLine = true)
        }
        Row(horizontalArrangement = Arrangement.spacedBy(space(1))) {
            group.themes.take(4).forEach { Dot(it.accent, 10) }
        }
        Txt("${group.themes.size}", c.muted, 12.sp)
        IconView(Icon.CaretDownBold, 12.dp, c.muted, Modifier.rotate(if (open) 180f else 0f))
    }
}

@Composable
private fun ThemeRow(entry: ThemeEntry, active: Boolean, onClick: () -> Unit) {
    val c = colors
    val shape = RoundedCornerShape(Radius.md)
    Row(
        Modifier.fillMaxWidth().clip(shape).background(if (active) c.surfaceRaised else Color.Transparent).border(1.dp, if (active) c.accent else c.border, shape)
            .semantics(mergeDescendants = true) { selected = active; contentDescription = "${entry.name}. ${entry.note}" }
            .clickable(role = Role.Button, onClick = onClick).padding(horizontal = space(3), vertical = 10.dp),
        horizontalArrangement = Arrangement.spacedBy(space(3)),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Dot(entry.accent, 28)
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(1.dp)) {
            Txt(entry.name, c.text, 15.sp, weight = if (active) FontWeight.W600 else FontWeight.W500)
            Txt(entry.source?.let { "${entry.note} · $it" } ?: entry.note, c.muted, 12.sp, oneLine = true)
        }
        if (active) IconView(Icon.CheckCircleFill, 20.dp, c.accent) else Spacer(Modifier.size(20.dp))
    }
}

@Composable
private fun Dot(color: Color?, size: Int) {
    Box(Modifier.size(size.dp).clip(CircleShape).background(color ?: Color.Gray).border(1.dp, colors.border, CircleShape))
}
