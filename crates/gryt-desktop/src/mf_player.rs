use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use windows::Win32::Foundation::{HMODULE, RECT};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::core::{BSTR, Interface, Result, implement};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Loading,
    Ready,
    Failed,
}

struct Gpu {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    manager: IMFDXGIDeviceManager,
}

// SAFETY: the device is multithread-protected, and the context is only used under CHAINS' lock.
unsafe impl Send for Gpu {}
unsafe impl Sync for Gpu {}

static GPU: OnceLock<Option<Gpu>> = OnceLock::new();
static CHAINS: Mutex<Option<HashMap<u64, ((u32, u32), IDXGISwapChain1)>>> = Mutex::new(None);

fn gpu() -> Option<&'static Gpu> {
    GPU.get_or_init(|| {
        let made = || -> Result<Gpu> {
            let (mut device, mut context) = (None, None);
            unsafe {
                D3D11CreateDevice(
                    None,
                    D3D_DRIVER_TYPE_HARDWARE,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                    None,
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    Some(&mut context),
                )?;
                let (device, context): (ID3D11Device, ID3D11DeviceContext) = (device.unwrap(), context.unwrap());
                let _ = device.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
                let (mut token, mut manager) = (0, None);
                MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
                let manager = manager.unwrap();
                manager.ResetDevice(&device, token)?;
                Ok(Gpu { device, context, manager })
            }
        };
        made().inspect_err(|e| eprintln!("media    gpu: {e}")).ok()
    })
    .as_ref()
}

#[implement(IMFMediaEngineNotify)]
struct Notify(Arc<AtomicBool>);

impl IMFMediaEngineNotify_Impl for Notify_Impl {
    fn EventNotify(&self, event: u32, _: usize, _: u32) -> Result<()> {
        if event == MF_MEDIA_ENGINE_EVENT_ERROR.0 as u32 {
            self.0.store(true, Ordering::Relaxed);
        }
        crate::wake();
        Ok(())
    }
}

pub struct Player {
    engine: IMFMediaEngine,
    failed: Arc<AtomicBool>,
    id: Option<u64>,
    last: Cell<Option<i64>>,
    shown: Cell<bool>,
    pending: RefCell<Option<String>>,
}

impl Player {
    pub fn open(source: &str, video: bool) -> Option<Player> {
        Self::open_as(source, video).inspect_err(|e| eprintln!("media    open {source}: {e}")).ok()
    }

    pub fn open_bgra(source: &str) -> Option<Player> {
        Self::open(source, true)
    }

    fn open_as(source: &str, video: bool) -> Result<Player> {
        crate::h264::start()?;
        let failed = Arc::new(AtomicBool::new(false));
        let notify: IMFMediaEngineNotify = Notify(failed.clone()).into();
        unsafe {
            let mut attributes = None;
            MFCreateAttributes(&mut attributes, 3)?;
            let attributes = attributes.unwrap();
            attributes.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &notify)?;
            let gpu = if video { gpu() } else { None };
            if let Some(gpu) = gpu {
                attributes.SetUnknown(&MF_MEDIA_ENGINE_DXGI_MANAGER, &gpu.manager)?;
                attributes.SetUINT32(&MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32)?;
            }
            let flags = if video { 0 } else { MF_MEDIA_ENGINE_AUDIOONLY.0 as u32 };
            let factory: IMFMediaEngineClassFactory = CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_ALL)?;
            let engine = factory.CreateInstance(flags, &attributes)?;
            let id = gpu.map(|_| UNDERLAY | (hashed(source) >> 2));
            let player = Player { engine, failed, id, last: Cell::new(None), shown: Cell::new(false), pending: RefCell::new(Some(source.to_string())) };
            player.settle();
            Ok(player)
        }
    }

    // The engine gets its source only once the first bytes pass the allowlist; a refused file shows as failed.
    fn settle(&self) {
        let Some(source) = self.pending.borrow().clone() else { return };
        let Some(ok) = admitted(&source) else { return };
        self.pending.replace(None);
        if !ok || unsafe { self.engine.SetSource(&BSTR::from(url_of(&source))) }.is_err() {
            self.failed.store(true, Ordering::Relaxed);
        }
    }

    pub fn status(&self) -> Status {
        self.settle();
        if self.failed.load(Ordering::Relaxed) {
            return Status::Failed;
        }
        match unsafe { self.engine.GetReadyState() } {
            0 => Status::Loading,
            _ => Status::Ready,
        }
    }

    pub fn play(&self) {
        if self.pending.borrow().is_some() {
            let _ = unsafe { self.engine.SetAutoPlay(true) };
        }
        let _ = unsafe { self.engine.Play() };
    }

    pub fn pause(&self) {
        let _ = unsafe { self.engine.SetAutoPlay(false) };
        let _ = unsafe { self.engine.Pause() };
    }

    pub fn playing(&self) -> bool {
        self.settle();
        if self.pending.borrow().is_some() {
            return false;
        }
        unsafe { !self.engine.IsPaused().as_bool() && !self.engine.IsEnded().as_bool() }
    }

    pub fn seek(&self, to: f64) {
        let _ = unsafe { self.engine.SetCurrentTime(to.max(0.0)) };
    }

    pub fn set_volume(&self, volume: f32, muted: bool) {
        unsafe {
            let _ = self.engine.SetVolume(f64::from(volume.clamp(0.0, 1.0)));
            let _ = self.engine.SetMuted(muted);
        }
    }

    pub fn set_rate(&self, rate: f64) {
        unsafe {
            let _ = self.engine.SetDefaultPlaybackRate(rate);
            let _ = self.engine.SetPlaybackRate(rate);
        }
    }

    pub fn time(&self) -> f64 {
        unsafe { self.engine.GetCurrentTime() }.max(0.0)
    }

    pub fn duration(&self) -> f64 {
        Some(unsafe { self.engine.GetDuration() }).filter(|s| s.is_finite() && *s > 0.0).unwrap_or(0.0)
    }

    pub fn buffered_end(&self) -> f64 {
        let now = self.time();
        let Ok(ranges) = (unsafe { self.engine.GetBuffered() }) else { return 0.0 };
        for i in 0..unsafe { ranges.GetLength() } {
            let (Ok(start), Ok(end)) = (unsafe { ranges.GetStart(i) }, unsafe { ranges.GetEnd(i) }) else { continue };
            if start <= now + 0.5 && now <= end {
                return end;
            }
        }
        0.0
    }

    pub fn size(&self) -> Option<(f64, f64)> {
        let (mut w, mut h) = (0u32, 0u32);
        unsafe { self.engine.GetNativeVideoSize(Some(&mut w), Some(&mut h)) }.ok()?;
        (w > 0 && h > 0).then_some((f64::from(w), f64::from(h)))
    }

    fn fresh(&self) -> bool {
        let Ok(pts) = (unsafe { self.engine.OnVideoStreamTick() }) else { return false };
        // S_FALSE (no new frame) is still Ok here, so a new frame is a new timestamp.
        self.last.replace(Some(pts)) != Some(pts)
    }

    pub fn frame(&self) -> Option<gpui::SurfaceSource> {
        self.settle();
        let (id, gpu, (w, h)) = (self.id?, gpu()?, self.native()?);
        let tile = crate::video_presenter::tile_size(id).unwrap_or((w, h));
        let fresh = self.fresh();
        let mut chains = CHAINS.lock().unwrap();
        let chains = chains.get_or_insert_with(Default::default);
        let resized = match chains.get_mut(&id) {
            Some((size, swap)) if *size != tile => {
                unsafe {
                    gpu.context.ClearState();
                    gpu.context.Flush();
                    swap.ResizeBuffers(0, tile.0, tile.1, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0)).ok()?;
                }
                *size = tile;
                true
            }
            Some(_) => false,
            None => {
                let swap = chain(gpu, tile).inspect_err(|e| eprintln!("media    swap chain: {e}")).ok()?;
                gpui_windows::register_underlay(id, swap.cast().ok()?);
                chains.insert(id, (tile, swap));
                true
            }
        };
        if fresh || resized || !self.shown.get() {
            let swap = &chains[&id].1;
            let fit = crate::video_presenter::fit((w, h), tile);
            let black = MFARGB { rgbBlue: 0, rgbGreen: 0, rgbRed: 0, rgbAlpha: 255 };
            unsafe {
                let back: ID3D11Texture2D = swap.GetBuffer(0).ok()?;
                self.engine.TransferVideoFrame(&back, None, &fit, Some(&black)).ok()?;
                swap.Present(0, DXGI_PRESENT(0)).ok().ok()?;
            }
            self.shown.set(true);
        }
        Some(gpui::SurfaceSource::Underlay(id))
    }

    pub fn frame_bgra(&self) -> Option<(u32, u32, Vec<u8>)> {
        self.settle();
        let (gpu, (w, h)) = (gpu()?, self.native()?);
        if !self.fresh() {
            return None;
        }
        let _held = CHAINS.lock().unwrap();
        unsafe {
            let desc = D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32 | D3D11_BIND_SHADER_RESOURCE.0 as u32,
                ..Default::default()
            };
            let mut target = None;
            gpu.device.CreateTexture2D(&desc, None, Some(&mut target)).ok()?;
            let target = target?;
            let whole = RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 };
            self.engine.TransferVideoFrame(&target, None, &whole, None).ok()?;
            let staging_desc = D3D11_TEXTURE2D_DESC { Usage: D3D11_USAGE_STAGING, BindFlags: 0, CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32, ..desc };
            let mut staging = None;
            gpu.device.CreateTexture2D(&staging_desc, None, Some(&mut staging)).ok()?;
            let staging = staging?;
            gpu.context.CopyResource(&staging, &target);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            gpu.context.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped)).ok()?;
            let base = mapped.pData as *const u8;
            let mut out = Vec::with_capacity((w * h * 4) as usize);
            for row in 0..h as usize {
                out.extend_from_slice(std::slice::from_raw_parts(base.add(row * mapped.RowPitch as usize), w as usize * 4));
            }
            gpu.context.Unmap(&staging, 0);
            Some((w, h, out))
        }
    }

    fn native(&self) -> Option<(u32, u32)> {
        let (w, h) = self.size()?;
        Some((w as u32, h as u32))
    }
}

const UNDERLAY: u64 = 1 << 63;

fn hashed(source: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    source.hash(&mut h);
    h.finish()
}

static SNIFFED: Mutex<Option<HashMap<String, Option<bool>>>> = Mutex::new(None);

fn admitted(source: &str) -> Option<bool> {
    let mut all = SNIFFED.lock().expect("sniffed");
    let all = all.get_or_insert_with(HashMap::new);
    if let Some(known) = all.get(source) {
        return *known;
    }
    all.insert(source.to_string(), None);
    let source = source.to_string();
    std::thread::spawn(move || {
        let ok = head(&source).is_some_and(|b| gryt_core::media_sniff::allowed(&b));
        if !ok {
            eprintln!("media    refused {source}: not a known audio or video format");
        }
        SNIFFED.lock().expect("sniffed").get_or_insert_with(HashMap::new).insert(source, Some(ok));
        crate::wake();
    });
    None
}

fn head(source: &str) -> Option<Vec<u8>> {
    let web = |s: &str| s.starts_with("http://") || s.starts_with("https://");
    if !web(source) {
        let mut bytes = Vec::with_capacity(16);
        std::io::Read::read_to_end(&mut std::io::Read::take(std::fs::File::open(source).ok()?, 16), &mut bytes).ok()?;
        return Some(bytes);
    }
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().ok()?;
    let mut url = source.to_string();
    for _ in 0..4 {
        let r = rt.block_on(gryt_core::http::send_with_headers("GET", &url, 64 * 1024, None, None, &[("Range", "bytes=0-15")])).ok()?;
        match (r.status, r.location) {
            (200 | 206, _) => return Some(r.body),
            (301 | 302 | 303 | 307 | 308, Some(to)) if web(&to) => url = to,
            (301 | 302 | 303 | 307 | 308, Some(to)) if to.starts_with('/') => {
                let host_end = url.find("://").map(|i| i + 3).and_then(|i| url[i..].find('/').map(|j| i + j)).unwrap_or(url.len());
                url = format!("{}{to}", &url[..host_end]);
            }
            _ => return None,
        }
    }
    None
}

fn url_of(source: &str) -> String {
    if source.starts_with("http://") || source.starts_with("https://") {
        source.to_string()
    } else {
        format!("file:///{}", source.replace('\\', "/").replace(' ', "%20"))
    }
}

fn chain(gpu: &Gpu, (w, h): (u32, u32)) -> Result<IDXGISwapChain1> {
    unsafe {
        let dxgi: IDXGIDevice = gpu.device.cast()?;
        let factory: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: w,
            Height: h,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            AlphaMode: DXGI_ALPHA_MODE_IGNORE,
            ..Default::default()
        };
        factory.CreateSwapChainForComposition(&gpu.device, &desc, None)
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        unsafe {
            let _ = self.engine.Pause();
            let _ = self.engine.Shutdown();
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_local_path_becomes_a_file_url() {
        assert_eq!(super::url_of(r"C:\Users\A B\clip.mp4"), "file:///C:/Users/A%20B/clip.mp4");
        assert_eq!(super::url_of("https://x/y.mp4"), "https://x/y.mp4");
    }
}

#[cfg(test)]
mod sniff_tests {
    fn passes(name: &str, bytes: &[u8]) -> bool {
        let path = std::env::temp_dir().join(name);
        std::fs::write(&path, bytes).unwrap();
        super::head(path.to_str().unwrap()).is_some_and(|b| gryt_core::media_sniff::allowed(&b))
    }

    #[test]
    fn a_local_file_is_judged_by_its_bytes_not_its_name() {
        assert!(passes("gryt-sniff-wav.bin", b"RIFF\x24\0\0\0WAVEfmt \x10\0\0\0"));
        assert!(!passes("gryt-sniff-asf.mp4", &[0x30, 0x26, 0xb2, 0x75, 0x8e, 0x66, 0xcf, 0x11, 0xa6, 0xd9]));
        assert!(super::head("Z:/no/such/file.mp4").is_none());
    }
}
