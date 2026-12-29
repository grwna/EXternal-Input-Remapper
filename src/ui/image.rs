use std::ffi::c_void;
use std::fs;
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows::core::PCWSTR;
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Gdi::{
    CreateDIBSection, DeleteObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP,
    HGDIOBJ,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICConvertBitmapSource, WICDecodeMetadataCacheOnLoad, WICRect,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};

pub struct LoadedImage {
    pub hbitmap: HBITMAP,
    pub width: i32,
    pub height: i32,
}

impl Drop for LoadedImage {
    fn drop(&mut self) {
        if !self.hbitmap.is_invalid() {
            unsafe {
                let _ = DeleteObject(HGDIOBJ(self.hbitmap.0));
            }
        }
    }
}

// Loads PNG/BMP/JPG into a 32-bit premultiplied DIB section via WIC
// Caller must initialize COM STA on the current thread
pub fn load_image_wic(path: &Path) -> Result<LoadedImage, String> {
    let path_w: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| format!("CoCreateInstance(WICImagingFactory) failed: {e}"))?;
        let decoder = factory
            .CreateDecoderFromFilename(
                PCWSTR(path_w.as_ptr()),
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnLoad,
            )
            .map_err(|e| format!("failed to open image {}: {e}", path.display()))?;
        let frame = decoder
            .GetFrame(0)
            .map_err(|e| format!("failed to read image frame {}: {e}", path.display()))?;
        let converted = WICConvertBitmapSource(&GUID_WICPixelFormat32bppPBGRA, &frame)
            .map_err(|e| format!("failed to convert image format: {e}"))?;

        let mut width = 0u32;
        let mut height = 0u32;
        converted
            .GetSize(&mut width, &mut height)
            .map_err(|e| format!("failed to query image size: {e}"))?;
        if width == 0 || height == 0 {
            return Err("image has zero width or height".into());
        }
        let width_i32 = i32::try_from(width).map_err(|_| "image width overflow".to_string())?;
        let height_i32 = i32::try_from(height).map_err(|_| "image height overflow".to_string())?;
        let stride = width
            .checked_mul(4)
            .ok_or_else(|| "image stride overflow".to_string())?;
        let total_bytes = (stride as usize)
            .checked_mul(height as usize)
            .ok_or_else(|| "image buffer overflow".to_string())?;
        let total_bytes_u32 =
            u32::try_from(total_bytes).map_err(|_| "image buffer size overflow".to_string())?;

        // Negative biHeight requests a top-down DIB matching WIC row order
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width_i32,
                biHeight: -height_i32,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                biSizeImage: total_bytes_u32,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut bits: *mut c_void = std::ptr::null_mut();
        let hbitmap = CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
            .map_err(|e| format!("CreateDIBSection failed: {e}"))?;
        if bits.is_null() {
            let _ = DeleteObject(HGDIOBJ(hbitmap.0));
            return Err("CreateDIBSection returned null pixel buffer".into());
        }

        let rc = WICRect {
            X: 0,
            Y: 0,
            Width: width_i32,
            Height: height_i32,
        };
        let dst = std::slice::from_raw_parts_mut(bits as *mut u8, total_bytes);
        if let Err(e) = converted.CopyPixels(&rc, stride, dst) {
            let _ = DeleteObject(HGDIOBJ(hbitmap.0));
            return Err(format!("CopyPixels failed: {e}"));
        }

        // Pre-composite PBGRA pixels onto the shared canvas background
        let (bg_r, bg_g, bg_b) = crate::ui::canvas::CANVAS_BG_RGB;
        for px in dst.as_chunks_mut::<4>().0 {
            let a = px[3] as u32;
            if a < 255 {
                let inv_a = 255 - a;
                px[0] = (px[0] as u32 + (bg_b as u32 * inv_a + 127) / 255).min(255) as u8;
                px[1] = (px[1] as u32 + (bg_g as u32 * inv_a + 127) / 255).min(255) as u8;
                px[2] = (px[2] as u32 + (bg_r as u32 * inv_a + 127) / 255).min(255) as u8;
                px[3] = 255;
            }
        }

        Ok(LoadedImage {
            hbitmap,
            width: width_i32,
            height: height_i32,
        })
    }
}

fn sanitize_stem(device_id: &str) -> String {
    let clean: String = device_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if clean.is_empty() {
        "device".into()
    } else {
        clean
    }
}

// Copies a selected image into %APPDATA%\input-remapper\assets\<device_id>.<ext>
// Returns the relative config path assets/<device_id>.<ext>
pub fn copy_image_to_assets(
    src: &Path,
    assets_dir: &Path,
    device_id: &str,
) -> Result<String, String> {
    fs::create_dir_all(assets_dir)
        .map_err(|e| format!("failed to create assets dir {}: {e}", assets_dir.display()))?;
    let ext = src
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "png".into());
    let file_name = format!("{}.{}", sanitize_stem(device_id), ext);
    let dst = assets_dir.join(&file_name);
    let same = src
        .canonicalize()
        .ok()
        .is_some_and(|s| dst.canonicalize().ok().is_some_and(|d| s == d));
    if !same {
        fs::copy(src, &dst)
            .map_err(|e| format!("failed to copy {} -> {}: {e}", src.display(), dst.display()))?;
    }
    Ok(format!("assets/{file_name}"))
}
