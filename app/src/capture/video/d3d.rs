//! D3D11/DXGI: Grafikkarten und Monitore auflisten, Geraet anlegen, Textur zur CPU lesen.

use windows::core::{Interface, Result};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Win32::Foundation::{HMODULE, LUID, RECT};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::System::WinRT::Direct3D11::CreateDirect3D11DeviceFromDXGIDevice;

pub struct Output {
    pub name: String,
    pub rect: RECT,
    pub monitor: HMONITOR,
    pub output: IDXGIOutput,
}

pub struct Adapter {
    pub index: u32,
    pub name: String,
    pub vendor: u32,
    pub luid: LUID,
    pub adapter: IDXGIAdapter1,
    pub outputs: Vec<Output>,
}

impl Adapter {
    pub fn vendor_name(&self) -> &'static str {
        match self.vendor {
            0x10DE => "NVIDIA",
            0x1002 => "AMD",
            0x8086 => "Intel",
            0x1414 => "Microsoft",
            _ => "?",
        }
    }
}

fn utf16(s: &[u16]) -> String {
    let n = s.iter().position(|&c| c == 0).unwrap_or(s.len());
    String::from_utf16_lossy(&s[..n])
}

pub fn adapters() -> Result<Vec<Adapter>> {
    let mut out = Vec::new();
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
        let mut i = 0;
        while let Ok(a) = factory.EnumAdapters1(i) {
            let d = a.GetDesc1()?;
            let mut outputs = Vec::new();
            let mut j = 0;
            while let Ok(o) = a.EnumOutputs(j) {
                let od = o.GetDesc()?;
                outputs.push(Output { name: utf16(&od.DeviceName), rect: od.DesktopCoordinates, monitor: od.Monitor, output: o });
                j += 1;
            }
            out.push(Adapter { index: i, name: utf16(&d.Description), vendor: d.VendorId, luid: d.AdapterLuid, adapter: a, outputs });
            i += 1;
        }
    }
    Ok(out)
}

pub fn luid_u64(l: LUID) -> u64 {
    ((l.HighPart as u32 as u64) << 32) | l.LowPart as u64
}

pub fn create_device(adapter: &IDXGIAdapter1) -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let mut dev = None;
    let mut ctx = None;
    unsafe {
        D3D11CreateDevice(
            adapter,
            D3D_DRIVER_TYPE_UNKNOWN,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
            Some(&[D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0]),
            D3D11_SDK_VERSION,
            Some(&mut dev),
            None,
            Some(&mut ctx),
        )?;
        let dev: ID3D11Device = dev.unwrap();
        // Media Foundation und der Encoder greifen aus eigenen Threads zu.
        let mt: ID3D11Multithread = dev.cast()?;
        let _ = mt.SetMultithreadProtected(true);
        Ok((dev, ctx.unwrap()))
    }
}

pub fn winrt_device(dev: &ID3D11Device) -> Result<IDirect3DDevice> {
    unsafe {
        let dxgi: IDXGIDevice = dev.cast()?;
        CreateDirect3D11DeviceFromDXGIDevice(&dxgi)?.cast()
    }
}

pub fn texture_desc(t: &ID3D11Texture2D) -> D3D11_TEXTURE2D_DESC {
    let mut d = D3D11_TEXTURE2D_DESC::default();
    unsafe { t.GetDesc(&mut d) };
    d
}

pub fn new_bgra(dev: &ID3D11Device, w: u32, h: u32, staging: bool) -> Result<ID3D11Texture2D> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: w,
        Height: h,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: if staging { D3D11_USAGE_STAGING } else { D3D11_USAGE_DEFAULT },
        BindFlags: if staging { 0 } else { (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32 },
        CPUAccessFlags: if staging { D3D11_CPU_ACCESS_READ.0 as u32 } else { 0 },
        MiscFlags: 0,
    };
    let mut t = None;
    unsafe { dev.CreateTexture2D(&desc, None, Some(&mut t))? };
    Ok(t.unwrap())
}

/// Ausschnitt einer BGRA-Textur zur CPU lesen (oben beginnend, dicht gepackt).
pub fn read_region(dev: &ID3D11Device, ctx: &ID3D11DeviceContext, src: &ID3D11Texture2D, x: u32, y: u32, w: u32, h: u32) -> Result<Vec<u8>> {
    let staging = new_bgra(dev, w, h, true)?;
    let bx = D3D11_BOX { left: x, top: y, front: 0, right: x + w, bottom: y + h, back: 1 };
    unsafe {
        ctx.CopySubresourceRegion(&staging, 0, 0, 0, 0, src, 0, Some(&bx));
        let mut m = D3D11_MAPPED_SUBRESOURCE::default();
        ctx.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
        let mut out = vec![0u8; (w * h * 4) as usize];
        for row in 0..h as usize {
            let s = std::slice::from_raw_parts((m.pData as *const u8).add(row * m.RowPitch as usize), (w * 4) as usize);
            out[row * (w * 4) as usize..(row + 1) * (w * 4) as usize].copy_from_slice(s);
        }
        ctx.Unmap(&staging, 0);
        Ok(out)
    }
}
