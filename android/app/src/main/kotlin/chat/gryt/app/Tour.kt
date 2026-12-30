package chat.gryt.app

import android.os.SystemClock
import android.provider.Settings
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameMillis
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Matrix
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.withTransform
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.unit.toSize
import chat.gryt.core.GrytSession
import chat.gryt.core.tr
import kotlinx.coroutines.delay
import org.json.JSONArray
import org.json.JSONObject
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.exp
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow
import kotlin.math.sin
import kotlin.math.sqrt
import kotlin.random.Random

enum class TourKind { First, Owner }

class TourStep(j: JSONObject) {
    val id: String = j.getString("id")
    val target: String = j.getString("target")
    val title: String = j.getString("title")
    val body: String = j.getString("body")
    val mood: String = j.getString("mood")
    val point = j.getBoolean("point")
    val enter = j.text("enter")
}

class TourScript(j: JSONObject) {
    val steps = j.getJSONArray("steps").objects().map(::TourStep)
    val ownerSteps = j.getJSONArray("owner_steps").objects().map(::TourStep)
    val hello: String = j.getString("hello")
    val bye: String = j.getString("bye")
    val ownerHello: String = j.getString("owner_hello")
    val ownerBye: String = j.getString("owner_bye")
    val ownerLater: String = j.getString("later")
    val firstAsk: String = j.getString("first_ask")
    val firstLater: String = j.getString("first_later")
    val notNow: String = j.getString("not_now")
    val show: String = j.getString("show")
    val halo = j.getDouble("halo").toFloat()
    val settle = j.getLong("settle_ms")
    val poll = j.getLong("poll_ms")
    val targetWait = j.getLong("target_wait_ms")
    val promptGrace = j.getLong("prompt_grace_ms")
    val helloMs = j.getLong("hello_ms")
    val byeMs = j.getLong("bye_ms")
    val fly = j.getLong("fly_ms")
    val force = j.getLong("force_ms")
    val size = j.getDouble("size").toFloat()
    val viewbox = j.getDouble("viewbox").toFloat()
    val owl: Map<String, Path> = j.getJSONObject("owl").let { o -> o.keys().asSequence().associateWith { pathOf(o.getJSONArray(it)) } }
}

class TourPlace(j: JSONObject) {
    val x = j.getDouble("x").toFloat()
    val y = j.getDouble("y").toFloat()
    val columnLeft = j.getDouble("column_left").toFloat()
    val columnWidth = j.getDouble("column_width").toFloat()
    val above = j.getBoolean("above")
}

object Tour {
    val script by lazy { GrytSession.ask(JSONObject(mapOf("type" to "tour_script")))?.let(::TourScript) }

    fun place(target: Rect?, width: Float, height: Float, columnHeight: Float): TourPlace? {
        val command = JSONObject(mapOf("type" to "tour_place", "width" to width, "height" to height, "column_height" to columnHeight))
        target?.let { command.put("target", JSONObject(mapOf("x" to it.left, "y" to it.top, "width" to it.width, "height" to it.height))) }
        return GrytSession.ask(command)?.optJSONObject("place")?.let(::TourPlace)
    }

    fun owl(pose: JSONObject): JSONArray = GrytSession.ask(JSONObject(mapOf("type" to "guide_owl", "pose" to pose)))?.optJSONArray("shapes") ?: JSONArray()
}

fun pathOf(segments: JSONArray) = Path().apply {
    for (s in segments.let { a -> (0 until a.length()).map(a::getJSONArray) }) {
        val n = (1 until s.length()).map { s.getDouble(it).toFloat() }
        when (s.getString(0)) {
            "M" -> moveTo(n[0], n[1])
            "L" -> lineTo(n[0], n[1])
            "C" -> cubicTo(n[0], n[1], n[2], n[3], n[4], n[5])
            "Q" -> quadraticTo(n[0], n[1], n[2], n[3])
            else -> close()
        }
    }
}

object TourTargets {
    val rects = mutableMapOf<String, Rect>()
}

fun Modifier.tourTarget(id: String?): Modifier = if (id == null) this else composed {
    DisposableEffect(id) { onDispose { TourTargets.rects.remove(id) } }
    onGloballyPositioned { TourTargets.rects[id] = Rect(it.positionInWindow(), it.size.toSize()) }
}

private fun Shell.enter(step: String?) {
    when (step) {
        "tab:you" -> { settingsOpen = false; tab = Tab.You }
        "tab:server" -> { settingsOpen = false; tab = Tab.Server }
        "server-settings" -> openSettings()
    }
}

private class Line(val id: String, val title: String, val body: String? = null)

@Composable
fun TourOverlay(shell: Shell, kind: TourKind) {
    val script = Tour.script ?: return
    val steps = if (kind == TourKind.Owner) script.ownerSteps else script.steps
    val density = LocalDensity.current.density
    val context = LocalContext.current
    val still = remember { Settings.Global.getFloat(context.contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f) == 0f }
    var origin by remember { mutableStateOf(Offset.Zero) }
    var box by remember { mutableStateOf(Size.Zero) }
    var later by remember { mutableStateOf(false) }
    val asks = remember { shell.tourAsks }
    var index by remember { mutableIntStateOf(0) }
    var rect by remember { mutableStateOf<Rect?>(null) }
    var waving by remember { mutableStateOf(true) }
    var focusing by remember { mutableStateOf(false) }
    var arrived by remember { mutableStateOf(false) }
    var bye by remember { mutableStateOf(false) }
    var gone by remember { mutableStateOf(false) }
    val step = steps[index]
    val next = { if (index == steps.size - 1) bye = true else index++ }

    // A target scrolled or paged off screen counts as missing.
    fun measure(id: String): Rect? {
        val r = TourTargets.rects[id] ?: return null
        val local = Rect((r.left - origin.x) / density, (r.top - origin.y) / density, (r.right - origin.x) / density, (r.bottom - origin.y) / density)
        return local.takeIf { Rect(Offset.Zero, box).contains(it.center) }
    }

    LaunchedEffect(Unit) {
        if (asks) return@LaunchedEffect
        delay(if (still) 0 else script.helloMs)
        waving = false
    }
    LaunchedEffect(waving, index) {
        if (waving) return@LaunchedEffect
        rect = null
        arrived = false
        val force = step.enter != null && !still
        focusing = force
        try {
            if (force) delay(script.force)
            shell.enter(step.enter)
            val entered = SystemClock.uptimeMillis()
            delay(if (still) 0 else script.settle)
            focusing = false
            while (!bye) {
                val found = measure(step.target)
                if (found != null) {
                    if (rect != found) rect = found
                } else if (SystemClock.uptimeMillis() - entered > script.targetWait) {
                    next()
                    return@LaunchedEffect
                }
                delay(script.poll)
            }
        } finally {
            focusing = false
        }
    }
    LaunchedEffect(rect != null) {
        if (rect == null) return@LaunchedEffect
        delay(if (still) 0 else script.fly)
        arrived = true
    }
    LaunchedEffect(bye) {
        if (!bye) return@LaunchedEffect
        delay(if (still) 1500 else script.byeMs)
        gone = true
        delay(450)
        shell.finishTour()
    }
    BackHandler { if (bye) shell.finishTour() else bye = true }

    val lit = if (arrived && !bye) rect else null
    var said = if (waving) Line("hello", if (kind == TourKind.Owner) script.ownerHello else if (asks) script.firstAsk else script.hello) else null
    if (lit != null) said = Line(step.id, step.title, step.body)
    if (bye) said = Line("bye", if (later) (if (kind == TourKind.Owner) script.ownerLater else script.firstLater) else if (kind == TourKind.Owner) script.ownerBye else script.bye)
    val cut = lit?.inflate(script.halo)
    val c = colors
    Box(
        Modifier.fillMaxSize()
            .onGloballyPositioned { origin = it.positionInWindow(); box = it.size.toSize() / density }
            .then(if (bye) Modifier else Modifier.pointerInput(Unit) { awaitPointerEventScope { while (true) awaitPointerEvent() } }),
    ) {
        Canvas(Modifier.fillMaxSize()) {
            val corner = CornerRadius(Radius.md.toPx())
            val hole = cut?.let { Rect(it.left * density, it.top * density, it.right * density, it.bottom * density) }
            drawPath(Path().apply { fillType = PathFillType.EvenOdd; addRect(Rect(Offset.Zero, size)); hole?.let { addRoundRect(RoundRect(it, corner)) } }, Color.Black.copy(alpha = 0.55f))
            hole?.let { drawRoundRect(c.accent, it.topLeft, it.size, corner, style = Stroke(2.dp.toPx())) }
        }
        GuideOwl(
            script, rect, said, if (waving || bye) "happy" else step.mood, (waving || bye) && !still, step.point, focusing && !bye, gone, box, still,
        ) {
            if (asks && waving && !bye) Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                GrytButton(script.notNow, Tone.Neutral, size = ButtonSize.Small) { later = true; bye = true }
                GrytButton(script.show, size = ButtonSize.Small) { waving = false }
            }
            if (lit != null) {
                Row(
                    Modifier.clip(RoundedCornerShape(Radius.full)).background(c.surfaceRaised).padding(start = 12.dp, end = 4.dp, top = 4.dp, bottom = 4.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Txt("${index + 1}/${steps.size}", c.muted, 12.sp)
                    GrytButton(tr("Skip"), Tone.Ghost, size = ButtonSize.Small) { bye = true }
                    if (index > 0) GrytButton(tr("Back"), Tone.Neutral, size = ButtonSize.Small) { index-- }
                    GrytButton(if (index == steps.size - 1) tr("Done") else tr("Next"), size = ButtonSize.Small) { next() }
                }
            }
        }
    }
}

private object Ease {
    val inOut = { t: Double -> if (t < 0.5) 4 * t * t * t else 1 - (-2 * t + 2).pow(3) / 2 }
    val out = { t: Double -> 1 - (1 - t).pow(4) }
    val `in` = { t: Double -> t * t * t }
    val spring = { t: Double -> if (t >= 1) 1.0 else 1 - exp(-6.5 * t) * cos(8.5 * t) }
}

private fun clock() = SystemClock.uptimeMillis().toDouble()

private class OwlMotion {
    class Tween(val from: Double, val to: Double, val start: Double, val dur: Double, val e: (Double) -> Double)
    val values = mutableMapOf("scale" to 0.0, "rise" to -1.0, "paws" to 0.0, "arm" to 0.0, "pop" to 0.0, "o" to 0.0, "aura" to 0.0)
    val tweens = mutableMapOf<String, Tween>()
    var pos: Offset? = null
    var vx = 0.0
    var vy = 0.0
    var lookX = 0.0
    var lookY = 0.0
    var lean = 0.0
    var last = clock()
    var settled = 1.0
    var looks = listOf(0.0 to 0.0)
    var wanderFrom = 0.0
    var wanderUntil = 0.0
    var wanderNext = clock() + 6000
    var talkUntil = 0.0
    var aim = 0.0
    var lastTarget: Rect? = null

    fun get(key: String, now: Double): Double {
        val tw = tweens[key] ?: return values[key] ?: 0.0
        val p = ((now - tw.start) / tw.dur).coerceIn(0.0, 1.0)
        if (p >= 1) {
            values[key] = tw.to
            tweens.remove(key)
        }
        return tw.from + (tw.to - tw.from) * tw.e(p)
    }

    fun to(key: String, v: Double, dur: Double, e: (Double) -> Double, still: Boolean) {
        if (still) {
            tweens.remove(key)
            values[key] = v
            return
        }
        val now = clock()
        tweens[key] = Tween(get(key, now), v, now, dur, e)
    }

    private fun spot(): Pair<Double, Double> {
        val angle = Random.nextDouble(0.0, 2 * Math.PI)
        val reach = 0.5 + Random.nextDouble(0.0, 0.5)
        return cos(angle) * reach to sin(angle) * reach
    }

    // Critically damped spring toward home; the eyes follow the target, or the flight, or a wander now and then.
    fun tick(now: Double, hx: Double, hy: Double, target: Rect?, waving: Boolean, still: Boolean): Offset {
        var x = pos?.x?.toDouble() ?: hx
        var y = pos?.y?.toDouble() ?: hy
        val dt = min(0.25, (now - last) / 1000)
        last = now
        if (still) {
            x = hx; y = hy; vx = 0.0; vy = 0.0
        } else {
            val k = 5.0
            val c = 2 * sqrt(k)
            var left = dt
            while (left > 0) {
                val step = min(1.0 / 60, left)
                val ax = k * (hx - x) - c * vx
                val ay = k * (hy - y) - c * vy
                vx += ax * step
                vy += ay * step
                x += vx * step
                y += vy * step
                lean += ((vx * 0.012 + ax * 0.004).coerceIn(-18.0, 18.0) - lean) * min(1.0, step * 10)
                left -= 1.0 / 60
            }
        }
        pos = Offset(x.toFloat(), y.toFloat())
        var want = 0.0 to 0.0
        if (target != null) {
            val dx = target.center.x - x
            val dy = target.center.y - y
            val d = max(hypot(dx, dy), 1.0)
            val m = min(1.0, d / 300)
            want = dx / d * m to dy / d * m
        }
        if (now > wanderNext) {
            looks = listOf(spot(), spot(), spot())
            wanderFrom = now
            wanderUntil = now + 5000 + Random.nextDouble(0.0, 1500.0)
            wanderNext = wanderUntil + 5000 + Random.nextDouble(0.0, 4000.0)
        }
        if (!still && now < wanderUntil) want = looks[min(looks.size - 1, ((now - wanderFrom) / 2200).toInt())]
        if (waving) want = 0.98 to -0.2
        val speed = hypot(vx, vy)
        val m = min(1.0, speed / 300)
        val gx = if (speed > 0) vx / speed else 0.0
        val gy = if (speed > 0) vy / speed else 0.0
        settled = if (still) 1.0 else settled + ((if (speed < 25) 1.0 else 0.0) - settled) * (1 - exp(-8 * dt))
        val follow = 1 - exp(-2.2 * dt)
        lookX += (want.first * (1 - m) + gx * m - lookX) * follow
        lookY += (want.second * (1 - m) + gy * m - lookY) * follow
        if (target != null) aim = Math.toDegrees(atan2(target.center.y - y, target.center.x - x))
        return pos!!
    }
}

@Composable
private fun GuideOwl(
    script: TourScript, target: Rect?, line: Line?, mood: String, waving: Boolean, point: Boolean, focusing: Boolean, gone: Boolean, box: Size, still: Boolean,
    controls: @Composable () -> Unit,
) {
    val m = remember { OwlMotion() }
    var said by remember { mutableStateOf<Line?>(null) }
    var face by remember { mutableStateOf("open") }
    var columnHeight by remember { mutableFloatStateOf(140f) }
    var frame by remember { mutableLongStateOf(0L) }
    val density = LocalDensity.current.density
    val c = colors
    val tuck = {
        m.to("arm", 0.0, 380.0, Ease.inOut, still)
        m.to("rise", 0.0, 420.0, Ease.inOut, still)
    }
    LaunchedEffect(Unit) { while (true) withFrameMillis { frame = it } }
    LaunchedEffect(Unit) {
        m.to("o", 1.0, 300.0, Ease.out, false)
        m.to("scale", 1.0, 700.0, Ease.spring, still)
        delay(if (still) 0 else 250)
        m.to("rise", -0.55, 600.0, Ease.out, still)
        delay(if (still) 0 else 600)
        m.to("rise", 0.0, 420.0, Ease.spring, still)
        m.to("paws", 1.0, 420.0, Ease.out, still)
    }
    // Words at 260ms each, then the mood shows; a wink opens again after 700ms.
    LaunchedEffect(line?.id) {
        if (line == null) {
            m.to("pop", 0.0, 280.0, Ease.`in`, still)
            if (!waving) tuck()
            return@LaunchedEffect
        }
        said = line
        face = "open"
        val talking = "${line.title} ${line.body.orEmpty()}".trim().split(Regex("\\s+")).size * 260L
        m.talkUntil = clock() + talking
        m.to("pop", 0.0, 1.0, Ease.out, true)
        m.to("pop", 1.0, 520.0, Ease.spring, still)
        if (point || waving) {
            m.to("rise", 1.0, 450.0, Ease.out, still)
            m.to("arm", 1.0, 520.0, Ease.spring, still)
        } else tuck()
        val events = mutableListOf<Pair<Long, () -> Unit>>(talking to { face = mood })
        if (mood == "wink") events += talking + 700 to { face = "open" }
        if (!waving) events += 700L + (line.title.length + (line.body?.length ?: 0)) * 38L to tuck
        var at = 0L
        for ((t, run) in events.sortedBy { it.first }) {
            delay(t - at)
            at = t
            run()
        }
    }
    LaunchedEffect(gone) {
        if (!gone) return@LaunchedEffect
        m.to("scale", 0.0, 400.0, Ease.`in`, still)
        m.to("o", 0.0, 400.0, Ease.`in`, false)
        m.to("pop", 0.0, 280.0, Ease.`in`, still)
    }
    LaunchedEffect(focusing) {
        if (focusing) m.to("arm", 0.0, 300.0, Ease.inOut, still)
        m.to("rise", if (focusing) 0.35 else 0.0, 500.0, Ease.inOut, still)
        m.to("aura", if (focusing) 1.0 else 0.0, if (focusing) 500.0 else 400.0, Ease.inOut, still)
    }
    LaunchedEffect(waving) { if (!waving) tuck() }

    frame.let { }
    val now = clock()
    if (target != null) m.lastTarget = target
    val place = Tour.place(m.lastTarget, box.width, box.height, columnHeight)
    val pos = m.tick(now, (place?.x ?: (box.width / 2)).toDouble(), (place?.y ?: (box.height / 2)).toDouble(), target, waving, still)
    val s = script.size
    val scale = m.get("scale", now).toFloat()
    val aura = m.get("aura", now).toFloat()
    val pop = m.get("pop", now).toFloat()
    val pose = JSONObject(
        mapOf(
            "look_x" to m.lookX, "look_y" to m.lookY, "rise" to m.get("rise", now), "arm" to m.get("arm", now) * m.settled,
            "aim" to if (waving) -40 + 22 * sin(now / 140) else m.aim,
            "left" to (!waving && target != null && target.center.x < (place?.x ?: pos.x) - 40),
            "shift" to (m.vx / 500).coerceIn(-1.0, 1.0), "paws" to m.get("paws", now), "mood" to if (focusing) "focus" else face,
            "now" to now, "talking" to (now < m.talkUntil), "still" to still,
        ),
    )
    val shapes = Tour.owl(pose)
    Box(Modifier.fillMaxSize().alpha(m.get("o", now).toFloat())) {
        if (aura > 0.01f) {
            Canvas(Modifier.offset((pos.x - s).dp, (pos.y - s).dp).size((s * 2).dp).alpha(aura * 0.9f).graphicsLayer { val k = (0.85f + 0.08f * sin(now / 420).toFloat()) * scale; scaleX = k; scaleY = k }) {
                for (r in listOf(1f, 0.9f, 0.8f, 0.7f, 0.6f)) drawCircle(c.accent.copy(alpha = 0.1f), size.width / 2 * r)
            }
        }
        Canvas(Modifier.offset((pos.x - s).dp, (pos.y - s).dp).size((s * 2).dp).clearAndSetSemantics {}.graphicsLayer { rotationZ = m.lean.toFloat(); scaleX = scale; scaleY = scale }) {
            val half = s.dp.toPx() / 2
            val k = s.dp.toPx() / script.viewbox
            val disc = script.owl["disc"] ?: Path()
            for (i in 0 until shapes.length()) {
                val sh = shapes.getJSONObject(i)
                val p = sh.get("path").let { if (it is String) script.owl[it] else pathOf(it as JSONArray) } ?: continue
                val t = sh.getJSONArray("t").let { a -> FloatArray(6) { a.getDouble(it).toFloat() } }
                val matrix = Matrix(floatArrayOf(t[0], t[1], 0f, 0f, t[2], t[3], 0f, 0f, 0f, 0f, 1f, 0f, t[4], t[5], 0f, 1f))
                val alpha = sh.getDouble("opacity").toFloat()
                withTransform({
                    translate(half, half)
                    scale(k, k, Offset.Zero)
                    if (sh.optBoolean("clip")) clipPath(disc)
                    transform(matrix)
                }) {
                    sh.text("fill")?.let { drawPath(p, hex(it), alpha) }
                        ?: sh.text("stroke")?.let { drawPath(p, hex(it), alpha, Stroke(sh.getDouble("width").toFloat(), cap = StrokeCap.Round)) }
                }
            }
        }
        if (place != null) {
            val top = if (place.above) pos.y - s / 2 - 12 - columnHeight else pos.y + s / 2 + 12
            Column(
                Modifier.offset((pos.x + place.columnLeft - place.x).dp, top.dp).width(place.columnWidth.dp)
                    .onGloballyPositioned { val h = it.size.height / density; if (kotlin.math.abs(columnHeight - h) > 1) columnHeight = h },
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                val shown = said
                if (shown != null && pop > 0.01f) {
                    val shape = RoundedCornerShape(16.dp)
                    Column(
                        Modifier.graphicsLayer {
                            val k = 0.6f + 0.4f * pop
                            scaleX = k; scaleY = k
                            transformOrigin = TransformOrigin(0f, if (place.above) 1f else 0f)
                            alpha = min(1f, pop * 1.5f)
                        }.shadow(12.dp, shape).clip(shape).background(c.text).padding(horizontal = 13.dp, vertical = 9.dp),
                    ) {
                        Txt(shown.title, c.bg, 17.sp, weight = FontWeight.W700, lineHeight = 22.sp)
                        shown.body?.let { Txt(it, c.bg.copy(alpha = 0.8f), 14.sp, Modifier.padding(top = 4.dp), lineHeight = 20.sp) }
                    }
                }
                controls()
            }
        }
    }
}

private fun hex(s: String) = Color(android.graphics.Color.parseColor(s))
