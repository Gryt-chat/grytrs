//! The primary monitor through Windows Graphics Capture: each new frame arrives as a D3D11 texture on our
//! own device, so it can go to the GPU encoder without a copy to CPU memory.

use std::sync::mpsc;
use std::time::Duration;

use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Win32::Foundation::{HMODULE, HWND, POINT};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::{HMONITOR, MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint};
use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::core::{IInspectable, Interface, Result};

/// A D3D11 device that both video and capture work on, safe to use from more than one thread.
pub fn video_device() -> Result<(ID3D11Device, ID3D11DeviceContext)> {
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
    }
    let device = device.unwrap();
    unsafe { device.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true) };
    Ok((device, context.unwrap()))
}

pub struct Capture {
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    arrived: mpsc::Receiver<()>,
    pub width: u32,
    pub height: u32,
}

impl Capture {
    /// The primary monitor at up to `fps`.
    pub fn primary(device: &ID3D11Device, fps: u32) -> Result<Capture> {
        let monitor = unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };
        Self::of(device, &crate::capture_sources::Source::Monitor { handle: monitor.0 as isize, primary: true, width: 0, height: 0 }, fps)
    }

    /// A monitor or a window at up to `fps`. Windows only honours the rate on builds that have MinUpdateInterval.
    pub fn of(device: &ID3D11Device, source: &crate::capture_sources::Source, fps: u32) -> Result<Capture> {
        use crate::capture_sources::Source;
        unsafe {
            let interop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
            let item: GraphicsCaptureItem = match source {
                Source::Monitor { handle, .. } => interop.CreateForMonitor(HMONITOR(*handle as *mut _))?,
                Source::Window { hwnd, .. } => interop.CreateForWindow(HWND(*hwnd as *mut _))?,
            };
            let size = item.Size()?;
            let dxgi: IDXGIDevice = device.cast()?;
            let winrt: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&dxgi)?.cast()?;
            let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&winrt, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, size)?;
            let (tx, arrived) = mpsc::sync_channel(1);
            pool.FrameArrived(&TypedEventHandler::<Direct3D11CaptureFramePool, IInspectable>::new(move |_, _| {
                let _ = tx.try_send(());
                Ok(())
            }))?;
            let session = pool.CreateCaptureSession(&item)?;
            let _ = session.SetIsCursorCaptureEnabled(true);
            let _ = session.SetIsBorderRequired(false);
            let _ = session.SetMinUpdateInterval(windows::Foundation::TimeSpan { Duration: 10_000_000 / fps.max(1) as i64 });
            session.StartCapture()?;
            Ok(Capture { pool, session, arrived, width: size.Width as u32, height: size.Height as u32 })
        }
    }

    /// The newest frame, waiting up to `wait` for one. Older frames still queued are skipped.
    pub fn next(&self, wait: Duration) -> Option<ID3D11Texture2D> {
        self.arrived.recv_timeout(wait).ok()?;
        let mut newest = None;
        while let Ok(frame) = self.pool.TryGetNextFrame() {
            newest = Some(frame);
        }
        let surface = newest?.Surface().ok()?;
        let access: IDirect3DDxgiInterfaceAccess = surface.cast().ok()?;
        unsafe { access.GetInterface::<ID3D11Texture2D>().ok() }
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}
