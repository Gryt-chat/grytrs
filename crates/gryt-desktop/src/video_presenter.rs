use std::collections::HashMap;
use std::sync::Mutex;

use gpui::{Bounds, Pixels, canvas, div, prelude::*};
use windows::Win32::Foundation::{HMODULE, RECT};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::Interface;

use gryt_core::face_framing as ff;
use gryt_core::spring::Spring;
use std::time::Instant;

use crate::h264::{Nv12, Picture, Texture};

static TILES: Mutex<Option<HashMap<u64, (u32, u32)>>> = Mutex::new(None);
static MIRRORED: Mutex<Vec<u64>> = Mutex::new(Vec::new());
static FRAMING: Mutex<Option<HashMap<u64, Glide>>> = Mutex::new(None);
static GLIDING: (Mutex<bool>, std::sync::Condvar) = (Mutex::new(false), std::sync::Condvar::new());
static PRESET: Mutex<Option<gryt_core::spring::Preset>> = Mutex::new(None);

pub fn glide() -> gryt_core::spring::Preset {
    *PRESET.lock().unwrap().get_or_insert_with(|| crate::camera_settings::face_tuning().glide())
}

pub fn set_glide(preset: gryt_core::spring::Preset) {
    *PRESET.lock().unwrap() = Some(preset);
}

// Springs rest by absolute distance, so framing runs in thousandths to stop within a pixel.
const SCALE: f64 = 1000.0;

struct Glide {
    x: Spring,
    y: Spring,
    at: Instant,
}

impl Glide {
    fn now(&mut self) -> (f64, f64) {
        let dt = self.at.elapsed().as_secs_f64();
        self.at = Instant::now();
        self.x.step(dt);
        self.y.step(dt);
        (self.x.value / SCALE, self.y.value / SCALE)
    }

    fn moving(&self) -> bool {
        !self.x.is_settled() || !self.y.is_settled()
    }
}

pub fn set_framing(id: u64, x: f64, y: f64) {
    let mut all = FRAMING.lock().unwrap();
    let preset = glide();
    let g = all.get_or_insert_with(Default::default).entry(id).or_insert_with(|| Glide { x: Spring::new(x * SCALE, preset), y: Spring::new(y * SCALE, preset), at: Instant::now() });
    if g.x.target != x * SCALE || g.y.target != y * SCALE {
        g.now();
        (g.x.preset, g.y.preset) = (preset, preset);
        g.x.set_target(x * SCALE);
        g.y.set_target(y * SCALE);
        drop(all);
        start_gliding();
    }
}

fn framing(id: u64) -> (f64, f64) {
    FRAMING.lock().unwrap().as_mut().and_then(|m| m.get_mut(&id)).map_or((0.5, 0.5), Glide::now)
}

// Tiles that changed size since their last picture. A still page sends no next one, so its surface is redrawn here.
static RESIZED: Mutex<Vec<u64>> = Mutex::new(vec![]);

fn refit() {
    let ids = std::mem::take(&mut *RESIZED.lock().unwrap());
    if let Some(surfaces) = SURFACES.lock().unwrap().as_mut().filter(|_| !ids.is_empty()) {
        for id in ids {
            if let Some(s) = surfaces.get_mut(&id) {
                let _ = s.refit().inspect_err(|e| eprintln!("video    refit: {e}"));
            }
        }
    }
}

fn gliding() -> Vec<u64> {
    FRAMING.lock().unwrap().as_ref().map(|m| m.iter().filter(|(_, g)| g.moving()).map(|(id, _)| *id).collect()).unwrap_or_default()
}

fn start_gliding() {
    let mut on = GLIDING.0.lock().unwrap();
    if !*on {
        *on = true;
        if std::thread::Builder::new().name("video-glide".into()).spawn(glide_loop).is_err() {
            *on = false;
        }
    }
}

fn glide_loop() {
    loop {
        refit();
        let ids = gliding();
        if ids.is_empty() {
            let mut on = GLIDING.0.lock().unwrap();
            if gliding().is_empty() && RESIZED.lock().unwrap().is_empty() {
                *on = false;
                return;
            }
            continue;
        }
        if let Some(surfaces) = SURFACES.lock().unwrap().as_mut() {
            for id in ids.into_iter().flat_map(|id| [id, id | SECOND, id | PREVIEW]) {
                if let Some(s) = surfaces.get_mut(&id) {
                    let _ = s.draw();
                }
            }
        }
        // SAFETY: DwmFlush takes no arguments and only blocks until the next composition.
        if unsafe { windows::Win32::Graphics::Dwm::DwmFlush() }.is_err() {
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
    }
}

pub fn set_mirrored(id: u64, on: bool) {
    let mut m = MIRRORED.lock().unwrap();
    m.retain(|i| *i != id);
    if on {
        m.push(id);
    }
}

const SECOND: u64 = 1 << 48;
const PREVIEW: u64 = 1 << 50;

pub fn second_view(id: u64) -> Option<u64> {
    Some(id | SECOND)
}

// The camera previews get their own surface: one id drawn in two places leaves a see-through hole where it isn't.
pub fn preview_view(id: u64) -> u64 {
    id | PREVIEW
}

pub fn popout_view(id: u64) -> u64 {
    id
}

pub fn video_tile(id: u64, radius: f32) -> impl IntoElement {
    video_tile_in(id, radius, radius)
}

pub fn video_tile_in(id: u64, top: f32, bottom: f32) -> impl IntoElement {
    div()
        .size_full()
        .relative()
        .child(gpui::surface(gpui::SurfaceSource::Underlay(id)).size_full().rounded_t(gpui::px(top)).rounded_b(gpui::px(bottom)))
        .child(
            canvas(
                move |bounds: Bounds<Pixels>, window, _| {
                    let scale = window.scale_factor();
                    let size = (
                        ((f32::from(bounds.size.width) * scale) as u32 & !1).max(2),
                        ((f32::from(bounds.size.height) * scale) as u32 & !1).max(2),
                    );
                    let was = TILES.lock().unwrap().get_or_insert_with(Default::default).insert(id, size);
                    if was.is_some_and(|w| w != size) {
                        RESIZED.lock().unwrap().push(id);
                        start_gliding();
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_full(),
        )
}

// Part of a stream. A surface here is as big as its tile, black bars and all, so the tile is what moves.
pub fn video_part(id: u64, hole: Bounds<Pixels>, tile: Bounds<Pixels>, _picture: Bounds<Pixels>, window: &mut gpui::Window) {
    if id & crate::film::FILM != 0 {
        let scale = window.scale_factor();
        let size = (((f32::from(tile.size.width) * scale) as u32 & !1).max(2), ((f32::from(tile.size.height) * scale) as u32 & !1).max(2));
        TILES.lock().unwrap().get_or_insert_with(Default::default).insert(id, size);
    }
    window.with_content_mask(Some(gpui::ContentMask { bounds: hole }), |window| window.paint_windows_surface(tile, gpui::SurfaceSource::Underlay(id), gpui::Corners::default()));
}

pub(crate) fn tile_size(id: u64) -> Option<(u32, u32)> {
    TILES.lock().unwrap().as_ref()?.get(&id).copied()
}

// One device for every surface and GPU decoder, so a decoded texture reaches a tile without leaving the GPU.
pub(crate) fn device() -> windows::core::Result<ID3D11Device> {
    static DEVICE: Mutex<Option<ID3D11Device>> = Mutex::new(None);
    let mut shared = DEVICE.lock().unwrap();
    if let Some(d) = shared.as_ref() {
        return Ok(d.clone());
    }
    let mut device = None;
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
            None,
        )?;
    }
    let device = device.unwrap();
    let _ = unsafe { device.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true) };
    Ok(shared.insert(device).clone())
}

// GPUI keeps the first swap chain an id showed, so each id keeps one surface for the whole run.
static SURFACES: Mutex<Option<HashMap<u64, Surface>>> = Mutex::new(None);

pub struct Presenter {
    id: u64,
}

impl Presenter {
    pub fn new(id: u64) -> windows::core::Result<Presenter> {
        let mut surfaces = SURFACES.lock().unwrap();
        let surfaces = surfaces.get_or_insert_with(Default::default);
        if !surfaces.contains_key(&id) {
            surfaces.insert(id, Surface::new(id)?);
        }
        Ok(Presenter { id })
    }

    pub fn present(&mut self, frame: &Nv12) -> windows::core::Result<()> {
        self.each(|s| s.present(frame))
    }

    pub fn show(&mut self, picture: &Picture) -> windows::core::Result<()> {
        match picture {
            Picture::Cpu(frame) => self.present(frame),
            Picture::Gpu(texture) => self.each(|s| s.present_texture(texture)),
        }
    }

    fn each(&mut self, mut present: impl FnMut(&mut Surface) -> windows::core::Result<()>) -> windows::core::Result<()> {
        let mut surfaces = SURFACES.lock().unwrap();
        let Some(surfaces) = surfaces.as_mut() else { return Ok(()) };
        for view in [self.id | SECOND, self.id | PREVIEW] {
            if !surfaces.contains_key(&view) && tile_size(view).is_some() {
                if let Ok(s) = Surface::new(view).inspect_err(|e| eprintln!("video    extra view {view:x}: {e}")) {
                    surfaces.insert(view, s);
                }
            }
            if let Some(s) = surfaces.get_mut(&view) {
                let _ = present(s);
            }
        }
        match surfaces.get_mut(&self.id) {
            Some(surface) => present(surface),
            None => Ok(()),
        }
    }
}

struct Surface {
    id: u64,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    video: ID3D11VideoDevice,
    video_context: ID3D11VideoContext,
    swap: IDXGISwapChain1,
    out: (u32, u32),
    input: Option<Input>,
}

struct Input {
    size: (u32, u32),
    out: (u32, u32),
    texture: ID3D11Texture2D,
    enumerator: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
    view: ID3D11VideoProcessorInputView,
}

const YUV_709_LIMITED: u32 = 1 << 2 | 1 << 4;

impl Surface {
    fn new(id: u64) -> windows::core::Result<Surface> {
        let device = device()?;
        let context = unsafe { device.GetImmediateContext()? };
        let out = tile_size(id).unwrap_or((640, 360));
        let swap = unsafe {
            let dxgi: IDXGIDevice = device.cast()?;
            let factory: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: out.0,
                Height: out.1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                AlphaMode: DXGI_ALPHA_MODE_IGNORE,
                ..Default::default()
            };
            factory.CreateSwapChainForComposition(&device, &desc, None)?
        };
        gpui_windows::register_underlay(id, swap.cast()?);
        Ok(Surface { id, video: device.cast()?, video_context: context.cast()?, device, context, swap, out, input: None })
    }

    fn present(&mut self, frame: &Nv12) -> windows::core::Result<()> {
        self.ready((frame.width, frame.height))?;
        let input = self.input.as_ref().unwrap();
        unsafe { self.context.UpdateSubresource(&input.texture, 0, None, frame.data.as_ptr() as _, frame.width, 0) };
        self.draw()
    }

    fn present_texture(&mut self, picture: &Texture) -> windows::core::Result<()> {
        self.ready((picture.width, picture.height))?;
        let input = self.input.as_ref().unwrap();
        let area = D3D11_BOX { left: 0, top: 0, front: 0, right: picture.width, bottom: picture.height, back: 1 };
        unsafe { self.context.CopySubresourceRegion(&input.texture, 0, 0, 0, 0, &picture.texture, picture.slice, Some(&area)) };
        self.draw()
    }

    fn ready(&mut self, size: (u32, u32)) -> windows::core::Result<()> {
        let want = tile_size(self.id).unwrap_or(self.out);
        if want != self.out {
            self.input = None;
            // ResizeBuffers fails while a released output view still waits on deferred destruction.
            unsafe {
                self.context.ClearState();
                self.context.Flush();
                self.swap.ResizeBuffers(0, want.0, want.1, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0)).inspect_err(|e| eprintln!("video    resize to {want:?}: {e}"))?
            };
            self.out = want;
        }
        if self.input.as_ref().is_none_or(|i| i.size != size || i.out != self.out) {
            self.input = Some(self.input_for(size).inspect_err(|e| eprintln!("video    processor for {size:?} to {:?}: {e}", self.out))?);
        }
        Ok(())
    }

    fn refit(&mut self) -> windows::core::Result<()> {
        let Some((texture, size)) = self.input.as_ref().map(|i| (i.texture.clone(), i.size)) else { return Ok(()) };
        if tile_size(self.id).is_none_or(|t| t == self.out) {
            return Ok(());
        }
        self.ready(size)?;
        unsafe { self.context.CopyResource(&self.input.as_ref().unwrap().texture, &texture) };
        self.draw()
    }

    fn draw(&mut self) -> windows::core::Result<()> {
        let Some(input) = self.input.as_ref() else { return Ok(()) };
        let size = input.size;
        unsafe {
            let back: ID3D11Texture2D = self.swap.GetBuffer(0)?;
            let desc = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 } },
            };
            let mut view = None;
            self.video.CreateVideoProcessorOutputView(&back, &input.enumerator, &desc, Some(&mut view)).inspect_err(|e| eprintln!("video    output view: {e}"))?;
            let whole = |(w, h): (u32, u32)| RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 };
            let (source, dest) = if self.id & 0xff == 0 { (cover(size, self.out, framing(self.id & !(SECOND | PREVIEW))), whole(self.out)) } else { (whole(size), fit(size, self.out)) };
            self.video_context.VideoProcessorSetStreamSourceRect(&input.processor, 0, true, Some(&source));
            self.video_context.VideoProcessorSetStreamDestRect(&input.processor, 0, true, Some(&dest));
            let stream = D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                pInputSurface: std::mem::ManuallyDrop::new(Some(input.view.clone())),
                ..Default::default()
            };
            if let Ok(v1) = self.video_context.cast::<ID3D11VideoContext1>() {
                let flip = MIRRORED.lock().unwrap().contains(&(self.id & !(SECOND | PREVIEW)));
                v1.VideoProcessorSetStreamMirror(&input.processor, 0, flip, flip, false);
            }
            let streams = [stream];
            let r = self.video_context.VideoProcessorBlt(&input.processor, view.as_ref().unwrap(), 0, &streams);
            let [mut stream] = streams;
            std::mem::ManuallyDrop::drop(&mut stream.pInputSurface);
            r.inspect_err(|e| eprintln!("video    blt: {e}"))?;
            self.swap.Present(0, DXGI_PRESENT(0)).ok()
        }
    }

    fn input_for(&self, size: (u32, u32)) -> windows::core::Result<Input> {
        unsafe {
            let desc = D3D11_TEXTURE2D_DESC {
                Width: size.0,
                Height: size.1,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_NV12,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32 | D3D11_BIND_SHADER_RESOURCE.0 as u32,
                ..Default::default()
            };
            let mut texture = None;
            self.device.CreateTexture2D(&desc, None, Some(&mut texture)).inspect_err(|e| eprintln!("video    nv12 texture: {e}"))?;
            let texture = texture.unwrap();
            let content = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
                InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
                InputFrameRate: DXGI_RATIONAL { Numerator: 60, Denominator: 1 },
                OutputFrameRate: DXGI_RATIONAL { Numerator: 60, Denominator: 1 },
                InputWidth: size.0,
                InputHeight: size.1,
                OutputWidth: self.out.0,
                OutputHeight: self.out.1,
                Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
                ..Default::default()
            };
            let enumerator = self.video.CreateVideoProcessorEnumerator(&content).inspect_err(|e| eprintln!("video    enumerator: {e}"))?;
            let processor = self.video.CreateVideoProcessor(&enumerator, 0).inspect_err(|e| eprintln!("video    processor: {e}"))?;
            let yuv = D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: YUV_709_LIMITED };
            self.video_context.VideoProcessorSetStreamColorSpace(&processor, 0, &yuv);
            self.video_context.VideoProcessorSetOutputColorSpace(&processor, &D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: 0 });
            self.video_context.VideoProcessorSetStreamFrameFormat(&processor, 0, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE);
            let view_desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                FourCC: 0,
                ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_VPIV { MipSlice: 0, ArraySlice: 0 } },
            };
            let mut view = None;
            self.video.CreateVideoProcessorInputView(&texture, &enumerator, &view_desc, Some(&mut view)).inspect_err(|e| eprintln!("video    input view: {e}"))?;
            Ok(Input { size, out: self.out, texture, enumerator, processor, view: view.unwrap() })
        }
    }
}

pub(crate) fn fit(picture: (u32, u32), tile: (u32, u32)) -> RECT {
    let (pw, ph) = (picture.0.max(1) as f64, picture.1.max(1) as f64);
    let (tw, th) = (tile.0 as f64, tile.1 as f64);
    let k = (tw / pw).min(th / ph);
    let (w, h) = ((pw * k).round() as i32, (ph * k).round() as i32);
    let (x, y) = ((tile.0 as i32 - w) / 2, (tile.1 as i32 - h) / 2);
    RECT { left: x, top: y, right: x + w, bottom: y + h }
}

fn cover(picture: (u32, u32), tile: (u32, u32), (fx, fy): (f64, f64)) -> RECT {
    let (pw, ph) = (picture.0.max(1) as f64, picture.1.max(1) as f64);
    let k = (tile.0.max(1) as f64 / pw).max(tile.1.max(1) as f64 / ph);
    let (w, h) = (tile.0.max(1) as f64 / k, tile.1.max(1) as f64 / k);
    let (x, y) = (ff::crop_start(fx, w / pw) * pw, ff::crop_start(fy, h / ph) * ph);
    RECT { left: x.round() as i32, top: y.round() as i32, right: (x + w).round() as i32, bottom: (y + h).round() as i32 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_view_never_lands_on_another_stream() {
        let top = crate::video_receive::underlay_of(u32::MAX, 0xff);
        assert_eq!(top & SECOND, 0);
        assert_eq!(second_view(top).unwrap() & !SECOND, top);
        assert_eq!(preview_view(top) & !PREVIEW, top);
    }

    #[test]
    fn a_picture_fits_its_tile_centred() {
        let r = fit((1920, 1080), (640, 480));
        assert_eq!((r.left, r.top, r.right, r.bottom), (0, 60, 640, 420));
        let r = fit((1080, 1920), (640, 480));
        assert_eq!((r.right - r.left, r.bottom - r.top), (270, 480));
        assert_eq!(r.left, 185);
    }

    #[test]
    fn a_camera_covers_its_tile_where_framing_points() {
        let r = cover((1280, 720), (300, 300), (0.5, 0.5));
        assert_eq!((r.left, r.top, r.right, r.bottom), (280, 0, 1000, 720));
        assert_eq!(cover((1280, 720), (300, 300), (0.0, 0.5)).left, 0);
        assert_eq!(cover((1280, 720), (300, 300), (1.0, 0.5)).right, 1280);
        assert_eq!(cover((1280, 720), (300, 300), (0.33, 0.5)).left, 62);
        let r = cover((720, 1280), (400, 200), (0.5, 0.0));
        assert_eq!((r.top, r.bottom), (0, 360));
        assert_eq!(cover((720, 1280), (400, 200), (0.5, 1.0)).bottom, 1280);
    }
}
