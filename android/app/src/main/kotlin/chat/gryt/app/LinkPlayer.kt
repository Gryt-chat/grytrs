package chat.gryt.app

import android.annotation.SuppressLint
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.view.ViewGroup
import android.webkit.CookieManager
import android.webkit.JavascriptInterface
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import chat.gryt.core.trf
import kotlin.math.ceil

// A site's own player, as on desktop. Nothing loads from the site until play is tapped, and starting one stops the last.
@Composable
fun LinkPlayer(shell: Shell, url: String, card: LinkCard, player: LinkPlayerPlace) {
    val c = colors
    val id = remember { Any() }
    var tall by remember { mutableStateOf<Int?>(null) }
    val shape = tall?.takeIf { shell.playingLink === id }?.let { Modifier.height(it.dp) } ?: if (player.height < 200) Modifier.height(player.height.dp) else Modifier.heightIn(max = 480.dp).aspectRatio(player.width.toFloat() / player.height.coerceAtLeast(1))
    val play = { shell.voicePlayer.stop(); shell.playingLink = id }
    val title = card.title ?: card.ask?.name ?: card.site
    DisposableEffect(id) { onDispose { if (shell.playingLink === id) shell.playingLink = null } }
    LaunchedEffect(url) {
        if (shell.openedLink != url) return@LaunchedEffect
        shell.openedLink = null
        if (card.image == null || isPost(player.src)) play()
    }
    Box(Modifier.fillMaxWidth().then(shape).clip(RoundedCornerShape(Radius.md)).background(c.surfaceHover)) {
        if (shell.playingLink === id) SitePlayer(if (c.bg.luminance() < 0.5f) player.src else player.srcLight ?: player.src, player.pageWidth) { tall = it } else {
            shell.image(card.image?.takeIf { card.ownImage || it.startsWith("https://") })?.let { Image(it, card.imageAlt, Modifier.fillMaxSize(), contentScale = ContentScale.Crop) }
            Box(
                Modifier.fillMaxSize().semantics { contentDescription = trf("Play {title}", "title" to title) }.clickable(role = Role.Button) { play() },
                contentAlignment = Alignment.Center,
            ) {
                Row(
                    Modifier.align(Alignment.TopCenter).fillMaxWidth().background(Brush.verticalGradient(listOf(Color.Black.copy(alpha = 0.65f), Color.Transparent))).padding(start = 14.dp, end = 14.dp, top = 12.dp, bottom = 24.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically,
                ) {
                    card.logo?.let { SiteLogo(it, 16.dp, Color.White) }
                    Txt(title, Color.White, 14.sp, weight = FontWeight.W600, oneLine = true)
                }
                Box(Modifier.size(48.dp).background(Color.Black.copy(alpha = 0.65f), CircleShape), contentAlignment = Alignment.Center) { IconView(Icon.PlayFill, 22.dp, Color.White) }
            }
        }
    }
}

// A post is as tall as it is, and says so once it has loaded. A video fills its box.
fun isPost(src: String) = src.startsWith("https://platform.twitter.com/") || src.startsWith("https://www.instagram.com/")

private const val POST_HEIGHT = """addEventListener('message',e=>{try{if(!/^https:\/\/(platform\.twitter|www\.instagram)\.com$/.test(e.origin))return;const d=typeof e.data=='string'?JSON.parse(e.data):e.data,x=d['twttr.embed'],h=x?x.method=='twttr.private.resize'&&x.params[0].height:d.type=='MEASURE'&&d.details.height;if(h>0)tall.set(h)}catch{}})"""

fun playerPage(src: String, width: Int? = null): String {
    val safe = src.replace("&", "&amp;").replace("\"", "&quot;").replace("<", "&lt;")
    return """<!doctype html><meta name="viewport" content="${width?.let { "width=$it" } ?: "width=device-width,initial-scale=1"}"><meta name="referrer" content="strict-origin-when-cross-origin">
        <style>html,body,iframe{margin:0;width:100%;height:100%;border:0;background:${if (isPost(src)) "transparent" else "#000"};overflow:hidden}</style>
        ${if (isPost(src)) "<script>$POST_HEIGHT</script>" else ""}
        <iframe src="$safe" allow="autoplay; encrypted-media; fullscreen; picture-in-picture" allowfullscreen></iframe>"""
}

// The page needs scripts to play anything. It keeps no cookies, reaches no files, and its links open in the browser.
@SuppressLint("SetJavaScriptEnabled")
@Composable
fun SitePlayer(src: String, width: Int?, tall: (Int) -> Unit = {}) = AndroidView(
    { context ->
        WebView(context).apply {
            // Left to wrap its content, the page would be measured with no height.
            layoutParams = ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
            settings.javaScriptEnabled = true
            settings.domStorageEnabled = true
            settings.useWideViewPort = width != null
            settings.loadWithOverviewMode = width != null
            settings.mediaPlaybackRequiresUserGesture = false
            settings.allowFileAccess = false
            settings.allowContentAccess = false
            CookieManager.getInstance().setAcceptThirdPartyCookies(this, false)
            setBackgroundColor(if (isPost(src)) android.graphics.Color.TRANSPARENT else android.graphics.Color.BLACK)
            if (isPost(src)) addJavascriptInterface(object {
                @JavascriptInterface fun set(h: Double) { post { tall(ceil(h).toInt().coerceIn(1, 1600)) } }
            }, "tall")
            webViewClient = object : WebViewClient() {
                override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
                    if (!request.isForMainFrame) return false
                    open(context, request.url)
                    return true
                }
            }
            loadDataWithBaseURL("http://localhost/", playerPage(src, width), "text/html", "utf-8", null)
        }
    },
    Modifier.fillMaxSize(),
    onRelease = { it.loadUrl("about:blank"); it.destroy() },
)

private fun open(context: Context, url: Uri) {
    if (url.scheme != "https" && url.scheme != "http") return
    try { context.startActivity(Intent(Intent.ACTION_VIEW, url).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) } catch (_: ActivityNotFoundException) {}
}
