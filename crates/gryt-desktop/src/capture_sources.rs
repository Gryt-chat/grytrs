//! What can be shared: every monitor, and the windows a person would pick from a list. Each comes with a small
//! picture taken through the same capture path the share uses, scaled on the GPU and read back.

use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GW_OWNER, GWL_EXSTYLE, MONITORINFOF_PRIMARY, GetWindow, GetWindowLongW, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
    WS_EX_TOOLWINDOW,
};
use windows::core::{BOOL, Interface, Result};

use crate::screen_capture::Capture;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    Monitor { handle: isize, primary: bool, width: i32, height: i32 },
    Window { hwnd: isize, title: String },
}

impl Source {
    pub fn label(&self, index: usize) -> String {
        match self {
            Source::Monitor { .. } => format!("Screen {}", index + 1),
            Source::Window { title, .. } => title.clone(),
        }
    }

    /// The tallest a share of this goes, and the display's refresh rate.
    pub fn limits(&self) -> (u32, u32) {
        use windows::Win32::Graphics::Gdi::{DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW, MONITOR_DEFAULTTONEAREST, MONITORINFOEXW, MonitorFromWindow};
        let (monitor, height) = match self {
            Source::Monitor { handle, height, .. } => (HMONITOR(*handle as _), *height as u32),
            Source::Window { hwnd, .. } => {
                let h = HWND(*hwnd as _);
                let mut r = RECT::default();
                let _ = unsafe { DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as _, size_of::<RECT>() as u32) };
                (unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) }, (r.bottom - r.top).max(0) as u32)
            }
        };
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        let mut mode = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
        let known = unsafe { GetMonitorInfoW(monitor, &mut info as *mut _ as *mut MONITORINFO) }.as_bool()
            && unsafe { EnumDisplaySettingsW(windows::core::PCWSTR(info.szDevice.as_ptr()), ENUM_CURRENT_SETTINGS, &mut mode) }.as_bool();
        (height, if known && mode.dmDisplayFrequency > 1 { mode.dmDisplayFrequency } else { 60 })
    }

    /// The same window or display, whatever its title is now.
    pub fn same(&self, other: &Source) -> bool {
        match (self, other) {
            (Source::Monitor { handle: a, .. }, Source::Monitor { handle: b, .. }) | (Source::Window { hwnd: a, .. }, Source::Window { hwnd: b, .. }) => a == b,
            _ => false,
        }
    }
}

/// Monitors first, the primary one leading, then windows in the order Windows stacks them.
pub fn list() -> Vec<Source> {
    let mut monitors: Vec<Source> = Vec::new();
    unsafe extern "system" fn monitor(m: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> BOOL {
        let out = unsafe { &mut *(out.0 as *mut Vec<Source>) };
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if unsafe { GetMonitorInfoW(m, &mut info) }.as_bool() {
            let r = info.rcMonitor;
            out.push(Source::Monitor {
                handle: m.0 as isize,
                primary: info.dwFlags & MONITORINFOF_PRIMARY != 0,
                width: r.right - r.left,
                height: r.bottom - r.top,
            });
        }
        true.into()
    }
    unsafe { EnumDisplayMonitors(None, None, Some(monitor), LPARAM(&mut monitors as *mut _ as isize)) };
    monitors.sort_by_key(|m| !matches!(m, Source::Monitor { primary: true, .. }));

    let mut windows: Vec<Source> = Vec::new();
    unsafe extern "system" fn window(h: HWND, out: LPARAM) -> BOOL {
        let out = unsafe { &mut *(out.0 as *mut Vec<Source>) };
        if let Some(title) = unsafe { pickable(h) } {
            out.push(Source::Window { hwnd: h.0 as isize, title });
        }
        true.into()
    }
    let _ = unsafe { EnumWindows(Some(window), LPARAM(&mut windows as *mut _ as isize)) };
    monitors.extend(windows);
    monitors
}

/// A window a person would recognise in a list: visible, titled, not owned, not a tool window, not cloaked, not ours,
/// and bigger than a sliver; suspended app frames are visible and uncloaked but have no size.
unsafe fn pickable(h: HWND) -> Option<String> {
    unsafe {
        if !IsWindowVisible(h).as_bool() || GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid()) {
            return None;
        }
        if GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0 {
            return None;
        }
        let mut r = RECT::default();
        let _ = DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as _, size_of::<RECT>() as u32);
        if r.right - r.left < 120 || r.bottom - r.top < 80 {
            return None;
        }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4);
        if cloaked != 0 {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid == std::process::id() {
            return None;
        }
        let mut buf = [0u16; 256];
        let n = GetWindowTextW(h, &mut buf);
        let title = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
        (!title.trim().is_empty()).then_some(title)
    }
}

/// The picker's pictures, one device for the lot. The share UI sees only this and `list`, so another
/// platform can stand in with the same few names.
pub struct Thumbnailer(ID3D11Device, ID3D11DeviceContext);

impl Thumbnailer {
    pub fn new() -> Option<Thumbnailer> {
        let (device, context) = crate::screen_capture::video_device().ok()?;
        Some(Thumbnailer(device, context))
    }

    /// One frame of `source`, scaled to fit `max` wide, as BGRA.
    pub fn of(&self, source: &Source, max: u32) -> Option<(u32, u32, Vec<u8>)> {
        thumbnail(&self.0, &self.1, source, max)
    }
}

/// One frame of `source`, scaled to fit `max` wide and read back as BGRA. None if nothing arrives in time.
pub fn thumbnail(device: &ID3D11Device, context: &ID3D11DeviceContext, source: &Source, max: u32) -> Option<(u32, u32, Vec<u8>)> {
    let capture = Capture::of(device, source, 30).ok()?;
    let frame = capture.next(Duration::from_millis(600))?;
    let (w, h) = (max.min(capture.width), (max.min(capture.width) as u64 * capture.height as u64 / capture.width.max(1) as u64) as u32);
    scale_to_cpu(device, context, &frame, capture.width, capture.height, w.max(2) & !1, h.max(2) & !1).ok()
}

fn scale_to_cpu(
    device: &ID3D11Device,
    context: &ID3D11DeviceContext,
    frame: &ID3D11Texture2D,
    in_w: u32,
    in_h: u32,
    w: u32,
    h: u32,
) -> Result<(u32, u32, Vec<u8>)> {
    unsafe {
        let video: ID3D11VideoDevice = device.cast()?;
        let video_context: ID3D11VideoContext = context.cast()?;
        let content = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: DXGI_RATIONAL { Numerator: 30, Denominator: 1 },
            InputWidth: in_w,
            InputHeight: in_h,
            OutputFrameRate: DXGI_RATIONAL { Numerator: 30, Denominator: 1 },
            OutputWidth: w,
            OutputHeight: h,
            Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
        };
        let enumerator = video.CreateVideoProcessorEnumerator(&content)?;
        let processor = video.CreateVideoProcessor(&enumerator, 0)?;
        let target = texture(device, w, h, D3D11_USAGE_DEFAULT, D3D11_BIND_RENDER_TARGET.0 as u32, 0)?;
        let staging = texture(device, w, h, D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0 as u32)?;
        let out_desc = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
            ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 } },
        };
        let mut out_view = None;
        video.CreateVideoProcessorOutputView(&target, &enumerator, &out_desc, Some(&mut out_view))?;
        let in_desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
            FourCC: 0,
            ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_VPIV { MipSlice: 0, ArraySlice: 0 } },
        };
        let mut in_view = None;
        video.CreateVideoProcessorInputView(frame, &enumerator, &in_desc, Some(&mut in_view))?;
        let streams = [D3D11_VIDEO_PROCESSOR_STREAM {
            Enable: true.into(),
            pInputSurface: std::mem::ManuallyDrop::new(in_view),
            ..Default::default()
        }];
        let r = video_context.VideoProcessorBlt(&processor, out_view.as_ref().unwrap(), 0, &streams);
        let [mut stream] = streams;
        std::mem::ManuallyDrop::drop(&mut stream.pInputSurface);
        r?;
        context.CopyResource(&staging, &target);
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        context.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h as usize {
            let row = std::slice::from_raw_parts((mapped.pData as *const u8).add(y * mapped.RowPitch as usize), w as usize * 4);
            out.extend_from_slice(row);
        }
        context.Unmap(&staging, 0);
        Ok((w, h, out))
    }
}

fn texture(device: &ID3D11Device, w: u32, h: u32, usage: D3D11_USAGE, bind: u32, cpu: u32) -> Result<ID3D11Texture2D> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: w,
        Height: h,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: usage,
        BindFlags: bind,
        CPUAccessFlags: cpu,
        MiscFlags: 0,
    };
    let mut t = None;
    unsafe { device.CreateTexture2D(&desc, None, Some(&mut t))? };
    Ok(t.unwrap())
}
