//! Windows.Graphics.Capture (WGC) fuer einen Monitor, ohne Fenster und ohne DispatcherQueue
//! (frei-threadiger Frame-Pool, Abholen per TryGetNextFrame).

use windows::core::{Interface, Result, HSTRING};
use windows::Foundation::Metadata::ApiInformation;
use windows::Foundation::TimeSpan;
use windows::Graphics::Capture::{Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::System::WinRT::Direct3D11::IDirect3DDxgiInterfaceAccess;
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;

pub struct Options {
    /// None = Standard nicht anfassen, Some(x) = IsBorderRequired setzen
    pub border: Option<bool>,
    pub cursor: bool,
    /// MinUpdateInterval in 100 ns (ab Windows 11 24H2)
    pub min_interval: Option<i64>,
}

pub struct Capture {
    pub item: GraphicsCaptureItem,
    pub pool: Direct3D11CaptureFramePool,
    pub session: GraphicsCaptureSession,
    pub width: i32,
    pub height: i32,
    pub report: Vec<String>,
}

pub struct Frame {
    pub frame: Direct3D11CaptureFrame,
    pub tex: ID3D11Texture2D,
    /// SystemRelativeTime in 100 ns (QPC-Basis)
    pub time: i64,
    /// wie viele Frames seit dem letzten Abholen kamen
    pub drained: u32,
}

impl Drop for Frame {
    fn drop(&mut self) {
        let _ = self.frame.Close();
    }
}

pub fn prop_present(class: &str, prop: &str) -> bool {
    ApiInformation::IsPropertyPresent(&HSTRING::from(class), &HSTRING::from(prop)).unwrap_or(false)
}

impl Capture {
    pub fn start_monitor(dev: &IDirect3DDevice, mon: HMONITOR, opt: &Options) -> Result<Self> {
        let mut report = Vec::new();
        let interop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        let item: GraphicsCaptureItem = unsafe { interop.CreateForMonitor(mon)? };
        let size = item.Size()?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(dev, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, size)?;
        let session = pool.CreateCaptureSession(&item)?;
        const S: &str = "Windows.Graphics.Capture.GraphicsCaptureSession";

        report.push(format!("api.IsBorderRequired vorhanden={}", prop_present(S, "IsBorderRequired")));
        report.push(format!("api.MinUpdateInterval vorhanden={}", prop_present(S, "MinUpdateInterval")));
        report.push(format!("api.IncludeSecondaryWindows vorhanden={}", prop_present(S, "IncludeSecondaryWindows")));

        if let Some(b) = opt.border {
            match session.SetIsBorderRequired(b) {
                Ok(()) => report.push(format!("SetIsBorderRequired({b}) = OK")),
                Err(e) => report.push(format!("SetIsBorderRequired({b}) = FEHLER {e:?}")),
            }
        }
        report.push(format!("IsBorderRequired gelesen = {:?}", session.IsBorderRequired()));
        session.SetIsCursorCaptureEnabled(opt.cursor)?;
        if let Some(mi) = opt.min_interval {
            match session.SetMinUpdateInterval(TimeSpan { Duration: mi }) {
                Ok(()) => report.push(format!("SetMinUpdateInterval({} ms) = OK", mi / 10_000)),
                Err(e) => report.push(format!("SetMinUpdateInterval = FEHLER {e:?}")),
            }
        }
        session.StartCapture()?;
        Ok(Capture { item, pool, session, width: size.Width, height: size.Height, report })
    }

    /// Alle wartenden Frames abholen, den neuesten zurueckgeben. Der Frame bleibt offen,
    /// bis `Frame` fallen gelassen wird, damit der Pool den Puffer nicht vorher neu belegt.
    pub fn latest(&self) -> Option<Frame> {
        let mut last: Option<Frame> = None;
        let mut n = 0;
        while let Ok(f) = self.pool.TryGetNextFrame() {
            n += 1;
            let time = f.SystemRelativeTime().map(|t| t.Duration).unwrap_or(0);
            let tex = f
                .Surface()
                .and_then(|s| s.cast::<IDirect3DDxgiInterfaceAccess>())
                .and_then(|a| unsafe { a.GetInterface::<ID3D11Texture2D>() });
            if let Some(old) = last.take() {
                let _ = old.frame.Close();
            }
            match tex {
                Ok(tex) => last = Some(Frame { frame: f, tex, time, drained: 0 }),
                Err(_) => {
                    let _ = f.Close();
                }
            }
        }
        last.map(|mut f| {
            f.drained = n;
            f
        })
    }

    pub fn stop(self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}
