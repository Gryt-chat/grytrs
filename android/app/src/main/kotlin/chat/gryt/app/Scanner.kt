package chat.gryt.app

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.Settings
import android.util.Log
import androidx.annotation.OptIn
import androidx.camera.camera2.Camera2Config
import androidx.camera.core.CameraSelector
import androidx.camera.core.CameraXConfig
import androidx.camera.core.ExperimentalGetImage
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLifecycleOwner
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.LifecycleOwner
import chat.gryt.core.tr
import com.google.mlkit.vision.barcode.BarcodeScannerOptions
import com.google.mlkit.vision.barcode.BarcodeScanning
import com.google.mlkit.vision.barcode.common.Barcode
import com.google.mlkit.vision.common.InputImage
import java.util.concurrent.Executors

class QrReader(private val onCode: (String) -> Unit) : ImageAnalysis.Analyzer {
    private val scanner = BarcodeScanning.getClient(BarcodeScannerOptions.Builder().setBarcodeFormats(Barcode.FORMAT_QR_CODE).build())

    @OptIn(markerClass = [ExperimentalGetImage::class])
    override fun analyze(image: ImageProxy) {
        val frame = image.image ?: return image.close()
        read(InputImage.fromMediaImage(frame, image.imageInfo.rotationDegrees)) { image.close() }
    }

    fun read(input: InputImage, done: () -> Unit = {}) {
        scanner.process(input)
            .addOnSuccessListener { codes -> codes.firstNotNullOfOrNull { it.rawValue }?.let(onCode) }
            .addOnCompleteListener { done() }
    }

    fun close() = scanner.close()
}

private class QrCamera(private val context: Context, private val owner: LifecycleOwner, private val reader: QrReader, private val failed: () -> Unit) {
    private val worker = Executors.newSingleThreadExecutor()
    private var provider: ProcessCameraProvider? = null
    private var stopped = false

    fun start(view: PreviewView) {
        runCatching { ProcessCameraProvider.configureInstance(CameraXConfig.Builder.fromConfig(Camera2Config.defaultConfig()).setMinimumLoggingLevel(Log.ERROR).build()) }
        val future = ProcessCameraProvider.getInstance(context)
        future.addListener({
            if (stopped) return@addListener
            val p = runCatching { future.get() }.getOrNull() ?: return@addListener failed()
            val preview = Preview.Builder().build().also { it.surfaceProvider = view.surfaceProvider }
            val analysis = ImageAnalysis.Builder().setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST).build().also { it.setAnalyzer(worker, reader) }
            if (runCatching { p.bindToLifecycle(owner, CameraSelector.DEFAULT_BACK_CAMERA, preview, analysis) }.isFailure) return@addListener failed()
            provider = p
        }, context.mainExecutor)
    }

    fun stop() {
        stopped = true
        provider?.unbindAll()
        worker.shutdown()
    }
}

@Composable
fun ScanBox(shell: Shell, prompt: String) {
    val c = colors
    val context = LocalContext.current
    val owner = LocalLifecycleOwner.current
    val shape = RoundedCornerShape(Radius.lg)
    Column(verticalArrangement = Arrangement.spacedBy(space(2))) {
        if (shell.cameraBlocked) {
            Column(Modifier.fillMaxWidth().clip(shape).background(c.surfaceRaised).padding(space(4)), Arrangement.spacedBy(space(3)), Alignment.CenterHorizontally) {
                Txt(tr("Gryt can’t use the camera. Turn it on for Gryt in Settings, or type it instead."), c.text, 15.sp, align = TextAlign.Center)
                GrytButton(tr("Open Settings"), Tone.Neutral) {
                    context.startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", context.packageName, null)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                }
            }
        } else {
            val reader = remember { QrReader(shell::scanned) }
            val camera = remember { QrCamera(context, owner, reader) { shell.show(tr("Gryt couldn’t open the camera"), tr("Type it instead.")) } }
            DisposableEffect(Unit) {
                onDispose {
                    camera.stop()
                    reader.close()
                }
            }
            AndroidView(
                { PreviewView(it).also(camera::start) },
                Modifier.fillMaxWidth().aspectRatio(1f).clip(shape).background(c.surfaceRaised).semantics { contentDescription = tr("Camera") },
            )
            Txt(shell.scanHint ?: prompt, if (shell.scanHint == null) c.muted else c.text, 14.sp, Modifier.fillMaxWidth(), align = TextAlign.Center)
        }
        GrytButton(tr("Stop scanning"), Tone.Ghost, Modifier.fillMaxWidth()) { shell.stopScan() }
    }
}
