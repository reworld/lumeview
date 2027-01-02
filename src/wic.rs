//! Zero-dependency Windows Imaging Component (WIC) decoder for modern container formats
//! (`HEIC / HEIF / HIF / AVIF`) and optional fast hardware/SIMD `JPEG` decoding.
//!
//! Delegating decoding to `windowscodecs.dll` avoids bundling patent-encumbered HEVC codecs
//! or bloating `lumeview.exe`, and supports DCT-accelerated scaling (`Scaler` -> `Converter` ->
//! `FlipRotator`) so rotation and BGRA conversion run strictly on the downscaled output.

use anyhow::Result;
use image::RgbaImage;
use std::path::Path;

/// Returns `true` for container extensions decoded via Windows WIC.
pub fn is_wic_modern_ext(ext: &str) -> bool {
    matches!(ext, "avif" | "heic" | "heif" | "hif")
}

/// Decodes the first frame of a WIC-supported image into pre-swizzled `BGRA8`, capped to `max_dim`,
/// applying EXIF `orientation` (`1..=8`) via `IWICBitmapFlipRotator` on the downscaled result.
/// Returns `(bgra, orig_w, orig_h, downscaled)` where `orig_w`/`orig_h` reflect post-rotation dims.
pub fn decode_wic_bgra_with_orientation(
    path: &Path,
    max_dim: u32,
    orientation: u32,
) -> Result<(RgbaImage, u32, u32, bool)> {
    #[cfg(windows)]
    {
        win::decode_wic(path, max_dim.max(1), orientation)
    }
    #[cfg(not(windows))]
    {
        let _ = (path, max_dim, orientation);
        Err(anyhow::anyhow!("Windows WIC 解码目前仅支持 Windows"))
    }
}

/// Decodes a thumbnail into pre-swizzled `BGRA8` capped to `max_dim`, honoring EXIF `orientation`.
pub fn decode_wic_thumbnail_with_orientation(
    path: &Path,
    max_dim: u32,
    orientation: u32,
) -> Result<RgbaImage> {
    let (bgra, _, _, _) = decode_wic_bgra_with_orientation(path, max_dim.max(1), orientation)?;
    Ok(bgra)
}

#[cfg(windows)]
mod win {
    use anyhow::{Result, anyhow};
    use image::RgbaImage;
    use std::cell::Cell;
    use std::ffi::{OsStr, c_void};
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use std::ptr::{null, null_mut};
    use std::sync::OnceLock;

    const COINIT_MULTITHREADED: u32 = 0;
    const COINIT_DISABLE_OLE1DDE: u32 = 4;
    const CLSCTX_INPROC_SERVER: u32 = 1;
    const GENERIC_READ: u32 = 0x8000_0000;
    const WIC_DECODE_METADATA_CACHE_ON_DEMAND: u32 = 0;
    const WIC_BITMAP_DITHER_TYPE_NONE: u32 = 0;
    const WIC_BITMAP_PALETTE_TYPE_CUSTOM: u32 = 0;
    const WIC_BITMAP_INTERPOLATION_MODE_FANT: u32 = 3;
    const WINCODEC_ERR_COMPONENTNOTFOUND: i32 = 0x8898_2F50u32 as i32;
    const WINCODEC_ERR_UNKNOWNIMAGEFORMAT: i32 = 0x8898_2F07u32 as i32;
    const RPC_E_CHANGED_MODE: i32 = 0x8001_0106u32 as i32;

    // WICBitmapTransformOptions verified from Windows SDK 10.0.26100.0 `um/wincodec.h`.
    const WIC_ROTATE_0: u32 = 0;
    const WIC_ROTATE_90: u32 = 0x1;
    const WIC_ROTATE_180: u32 = 0x2;
    const WIC_ROTATE_270: u32 = 0x3;
    const WIC_FLIP_HORIZONTAL: u32 = 0x8;
    const WIC_FLIP_VERTICAL: u32 = 0x10;

    fn exif_to_wic_transform(orientation: u32) -> u32 {
        match orientation {
            2 => WIC_FLIP_HORIZONTAL,
            3 => WIC_ROTATE_180,
            4 => WIC_FLIP_VERTICAL,
            5 => WIC_ROTATE_270 | WIC_FLIP_HORIZONTAL,
            6 => WIC_ROTATE_90,
            7 => WIC_ROTATE_90 | WIC_FLIP_HORIZONTAL,
            8 => WIC_ROTATE_270,
            _ => WIC_ROTATE_0,
        }
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    // Verified from Windows SDK 10.0.26100.0 `um/wincodec.h`.
    const CLSID_WIC_IMAGING_FACTORY: Guid = Guid {
        data1: 0xcaca_f262,
        data2: 0x9370,
        data3: 0x4615,
        data4: [0xa1, 0x3b, 0x9f, 0x55, 0x39, 0xda, 0x4c, 0x0a],
    };
    const IID_IWIC_IMAGING_FACTORY: Guid = Guid {
        data1: 0xec5e_c8a9,
        data2: 0xc395,
        data3: 0x4314,
        data4: [0x9c, 0x77, 0x54, 0xd7, 0xa9, 0x35, 0xff, 0x70],
    };
    const GUID_WIC_PIXEL_FORMAT_32BPP_BGRA: Guid = Guid {
        data1: 0x6fdd_c324,
        data2: 0x4e03,
        data3: 0x4bfe,
        data4: [0xb1, 0x85, 0x3d, 0x77, 0x76, 0x8d, 0xc9, 0x0f],
    };

    #[repr(C)]
    struct ComObj {
        vtbl: *const *const c_void,
    }

    struct ComGuard(*mut ComObj);

    impl Drop for ComGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let release: unsafe extern "system" fn(*mut ComObj) -> u32 =
                        std::mem::transmute(*(*self.0).vtbl.add(2));
                    release(self.0);
                }
            }
        }
    }

    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CoInitializeEx(pv_reserved: *mut c_void, dw_co_init: u32) -> i32;
        fn CoCreateInstance(
            rclsid: *const Guid,
            p_unk_outer: *mut c_void,
            dw_cls_context: u32,
            riid: *const Guid,
            ppv: *mut *mut c_void,
        ) -> i32;
    }

    /// Process-wide free-threaded MTA `IWICImagingFactory` pointer.
    /// Reusing a single MTA factory avoids per-photo `CoCreateInstance` / `CoUninitialize`
    /// codec teardown/re-init overhead (100-250ms on HEIF/HEVC) AND never runs COM `Release`
    /// inside a `thread_local!` destructor under the Windows NT loader lock.
    static MTA_WIC_FACTORY: OnceLock<usize> = OnceLock::new();

    thread_local! {
        // Tracks per-thread one-time MTA COM initialization without a Drop destructor.
        // 0 = uninitialized, 1 = MTA initialized, 2 = thread is already STA (`RPC_E_CHANGED_MODE`).
        static THREAD_COM_MODE: Cell<u8> = const { Cell::new(0) };
    }

    fn ensure_thread_com_mode() -> Result<u8> {
        THREAD_COM_MODE.with(|cell| {
            let cur = cell.get();
            if cur != 0 {
                return Ok(cur);
            }
            let co_hr = unsafe {
                CoInitializeEx(null_mut(), COINIT_MULTITHREADED | COINIT_DISABLE_OLE1DDE)
            };
            if co_hr == 0 || co_hr == 1 {
                cell.set(1);
                Ok(1)
            } else if co_hr == RPC_E_CHANGED_MODE {
                cell.set(2);
                Ok(2)
            } else {
                Err(anyhow!("初始化 COM 失败 (HRESULT {co_hr:#010x})"))
            }
        })
    }

    fn create_wic_factory() -> Result<*mut ComObj> {
        let mut factory_raw: *mut c_void = null_mut();
        let hr = unsafe {
            CoCreateInstance(
                &CLSID_WIC_IMAGING_FACTORY,
                null_mut(),
                CLSCTX_INPROC_SERVER,
                &IID_IWIC_IMAGING_FACTORY,
                &mut factory_raw,
            )
        };
        if hr < 0 || factory_raw.is_null() {
            return Err(anyhow!("创建 WIC 图像工厂失败 (HRESULT {hr:#010x})"));
        }
        Ok(factory_raw.cast::<ComObj>())
    }

    fn with_thread_factory<R>(f: impl FnOnce(*mut ComObj) -> Result<R>) -> Result<R> {
        let mode = ensure_thread_com_mode()?;
        if mode == 1 {
            let ptr = if let Some(&cached) = MTA_WIC_FACTORY.get() {
                cached as *mut ComObj
            } else {
                let created = create_wic_factory()?;
                match MTA_WIC_FACTORY.set(created as usize) {
                    Ok(()) => created,
                    Err(_) => {
                        // Another worker won the race; release our extra instance and use the shared one.
                        let _drop_extra = ComGuard(created);
                        *MTA_WIC_FACTORY.get().unwrap() as *mut ComObj
                    }
                }
            };
            return f(ptr);
        }
        // Fallback for threads already initialized as STA (e.g. UI thread): use a scoped instance.
        let scoped = ComGuard(create_wic_factory()?);
        f(scoped.0)
    }

    fn friendly_missing_codec(path: &Path, hr: i32) -> anyhow::Error {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        if hr == WINCODEC_ERR_COMPONENTNOTFOUND || hr == WINCODEC_ERR_UNKNOWNIMAGEFORMAT {
            if ext == "avif" {
                return anyhow!(
                    "{}",
                    crate::i18n::tr(
                        "系统缺少 AVIF 解码组件，请在 Microsoft Store 安装免费的「AV1 Video Extension」后重试",
                        "Missing Windows AVIF codec: install the free \"AV1 Video Extension\" from Microsoft Store and retry",
                    )
                );
            }
            if matches!(ext.as_str(), "heic" | "heif" | "hif") {
                return anyhow!(
                    "{}",
                    crate::i18n::tr(
                        "系统缺少 HEIC/HEIF 解码组件，请在 Microsoft Store 安装「HEIF 图像扩展」与「来自设备制造商的 HEVC 视频扩展」后重试",
                        "Missing Windows HEIC/HEIF codec: install \"HEIF Image Extensions\" and \"HEVC Video Extensions\" from Microsoft Store and retry",
                    )
                );
            }
        }
        anyhow!(
            "{} (HRESULT {hr:#010x})",
            crate::i18n::tr("Windows WIC 解码失败", "Windows WIC decode failed")
        )
    }

    pub fn decode_wic(
        path: &Path,
        max_dim: u32,
        orientation: u32,
    ) -> Result<(RgbaImage, u32, u32, bool)> {
        with_thread_factory(|factory_ptr| {
            let wide: Vec<u16> = OsStr::new(path)
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();

            // IWICImagingFactory::CreateDecoderFromFilename (slot 3)
            let mut decoder_raw: *mut ComObj = null_mut();
            let hr = unsafe {
                let f: unsafe extern "system" fn(
                    *mut ComObj,
                    *const u16,
                    *const Guid,
                    u32,
                    u32,
                    *mut *mut ComObj,
                ) -> i32 = std::mem::transmute(*(*factory_ptr).vtbl.add(3));
                f(
                    factory_ptr,
                    wide.as_ptr(),
                    null(),
                    GENERIC_READ,
                    WIC_DECODE_METADATA_CACHE_ON_DEMAND,
                    &mut decoder_raw,
                )
            };
            if hr < 0 || decoder_raw.is_null() {
                return Err(friendly_missing_codec(path, hr));
            }
            let decoder = ComGuard(decoder_raw);

            // IWICBitmapDecoder::GetFrame (slot 13)
            let mut frame_raw: *mut ComObj = null_mut();
            let hr = unsafe {
                let f: unsafe extern "system" fn(*mut ComObj, u32, *mut *mut ComObj) -> i32 =
                    std::mem::transmute(*(*decoder.0).vtbl.add(13));
                f(decoder.0, 0, &mut frame_raw)
            };
            if hr < 0 || frame_raw.is_null() {
                return Err(friendly_missing_codec(path, hr));
            }
            let frame = ComGuard(frame_raw);

            // IWICBitmapSource::GetSize (slot 3)
            let (mut raw_w, mut raw_h): (u32, u32) = (0, 0);
            let hr = unsafe {
                let f: unsafe extern "system" fn(*mut ComObj, *mut u32, *mut u32) -> i32 =
                    std::mem::transmute(*(*frame.0).vtbl.add(3));
                f(frame.0, &mut raw_w, &mut raw_h)
            };
            if hr < 0 || raw_w == 0 || raw_h == 0 {
                return Err(anyhow!("读取图像尺寸失败 (HRESULT {hr:#010x})"));
            }

            // Stage A: Scale directly from `frame` FIRST so WIC's JPEG codec can use DCT shrink-on-decode.
            let long_edge = raw_w.max(raw_h);
            let (scaled_w, scaled_h, downscaled) = if long_edge > max_dim {
                let scale = max_dim as f64 / long_edge as f64;
                (
                    ((raw_w as f64 * scale).round() as u32).max(1),
                    ((raw_h as f64 * scale).round() as u32).max(1),
                    true,
                )
            } else {
                (raw_w, raw_h, false)
            };

            let _scaler_guard;
            let after_scale_ptr: *mut ComObj = if downscaled {
                // IWICImagingFactory::CreateBitmapScaler (slot 11)
                let mut scaler_raw: *mut ComObj = null_mut();
                let hr = unsafe {
                    let f: unsafe extern "system" fn(*mut ComObj, *mut *mut ComObj) -> i32 =
                        std::mem::transmute(*(*factory_ptr).vtbl.add(11));
                    f(factory_ptr, &mut scaler_raw)
                };
                if hr < 0 || scaler_raw.is_null() {
                    return Err(anyhow!("创建 WIC 缩放器失败 (HRESULT {hr:#010x})"));
                }
                let scaler = ComGuard(scaler_raw);
                // IWICBitmapScaler::Initialize (slot 8)
                let hr = unsafe {
                    let f: unsafe extern "system" fn(
                        *mut ComObj,
                        *mut ComObj,
                        u32,
                        u32,
                        u32,
                    ) -> i32 = std::mem::transmute(*(*scaler.0).vtbl.add(8));
                    f(
                        scaler.0,
                        frame.0,
                        scaled_w,
                        scaled_h,
                        WIC_BITMAP_INTERPOLATION_MODE_FANT,
                    )
                };
                if hr < 0 {
                    return Err(anyhow!("WIC 缩放失败 (HRESULT {hr:#010x})"));
                }
                let ptr = scaler.0;
                _scaler_guard = Some(scaler);
                ptr
            } else {
                _scaler_guard = None;
                frame.0
            };

            // Stage B: Convert scaled pixels to 32bppBGRA (GPUI native byte order).
            // IWICImagingFactory::CreateFormatConverter (slot 10)
            let mut conv_raw: *mut ComObj = null_mut();
            let hr = unsafe {
                let f: unsafe extern "system" fn(*mut ComObj, *mut *mut ComObj) -> i32 =
                    std::mem::transmute(*(*factory_ptr).vtbl.add(10));
                f(factory_ptr, &mut conv_raw)
            };
            if hr < 0 || conv_raw.is_null() {
                return Err(anyhow!("创建 WIC 格式转换器失败 (HRESULT {hr:#010x})"));
            }
            let conv = ComGuard(conv_raw);

            // IWICFormatConverter::Initialize (slot 8)
            let hr = unsafe {
                let f: unsafe extern "system" fn(
                    *mut ComObj,
                    *mut ComObj,
                    *const Guid,
                    u32,
                    *mut c_void,
                    f64,
                    u32,
                ) -> i32 = std::mem::transmute(*(*conv.0).vtbl.add(8));
                f(
                    conv.0,
                    after_scale_ptr,
                    &GUID_WIC_PIXEL_FORMAT_32BPP_BGRA,
                    WIC_BITMAP_DITHER_TYPE_NONE,
                    null_mut(),
                    0.0,
                    WIC_BITMAP_PALETTE_TYPE_CUSTOM,
                )
            };
            if hr < 0 {
                return Err(anyhow!("转换像素格式到 BGRA8 失败 (HRESULT {hr:#010x})"));
            }

            // Stage C: Apply EXIF orientation on the already-downscaled image when needed.
            let xform_opt = exif_to_wic_transform(orientation);
            let _rot_guard;
            let (source_ptr, disp_w, disp_h) = if xform_opt != WIC_ROTATE_0 {
                // IWICImagingFactory::CreateBitmapFlipRotator (slot 13)
                let mut rot_raw: *mut ComObj = null_mut();
                let hr = unsafe {
                    let f: unsafe extern "system" fn(*mut ComObj, *mut *mut ComObj) -> i32 =
                        std::mem::transmute(*(*factory_ptr).vtbl.add(13));
                    f(factory_ptr, &mut rot_raw)
                };
                if hr < 0 || rot_raw.is_null() {
                    return Err(anyhow!("创建 WIC 旋转器失败 (HRESULT {hr:#010x})"));
                }
                let rot = ComGuard(rot_raw);
                // IWICBitmapFlipRotator::Initialize (slot 8)
                let hr = unsafe {
                    let f: unsafe extern "system" fn(*mut ComObj, *mut ComObj, u32) -> i32 =
                        std::mem::transmute(*(*rot.0).vtbl.add(8));
                    f(rot.0, conv.0, xform_opt)
                };
                if hr < 0 {
                    return Err(anyhow!("WIC 旋转失败 (HRESULT {hr:#010x})"));
                }
                let (mut rw, mut rh): (u32, u32) = (0, 0);
                let hr = unsafe {
                    let f: unsafe extern "system" fn(*mut ComObj, *mut u32, *mut u32) -> i32 =
                        std::mem::transmute(*(*rot.0).vtbl.add(3));
                    f(rot.0, &mut rw, &mut rh)
                };
                if hr < 0 || rw == 0 || rh == 0 {
                    return Err(anyhow!("读取旋转后尺寸失败 (HRESULT {hr:#010x})"));
                }
                let ptr = rot.0;
                _rot_guard = Some(rot);
                (ptr, rw, rh)
            } else {
                _rot_guard = None;
                (conv.0, scaled_w, scaled_h)
            };

            let stride = disp_w
                .checked_mul(4)
                .ok_or_else(|| anyhow!("图像尺寸溢出"))?;
            let total_bytes = (stride as usize)
                .checked_mul(disp_h as usize)
                .ok_or_else(|| anyhow!("图像缓冲区溢出"))?;
            let mut pixels = vec![0u8; total_bytes];

            // IWICBitmapSource::CopyPixels (slot 7)
            let hr = unsafe {
                let f: unsafe extern "system" fn(
                    *mut ComObj,
                    *const c_void,
                    u32,
                    u32,
                    *mut u8,
                ) -> i32 = std::mem::transmute(*(*source_ptr).vtbl.add(7));
                f(
                    source_ptr,
                    null(),
                    stride,
                    total_bytes as u32,
                    pixels.as_mut_ptr(),
                )
            };
            if hr < 0 {
                return Err(anyhow!("复制 WIC 像素数据失败 (HRESULT {hr:#010x})"));
            }

            let (orig_w, orig_h) = if matches!(orientation, 5..=8) {
                (raw_h, raw_w)
            } else {
                (raw_w, raw_h)
            };
            let img = RgbaImage::from_raw(disp_w, disp_h, pixels)
                .ok_or_else(|| anyhow!("构造 WIC 图像缓冲失败"))?;
            Ok((img, orig_w, orig_h, downscaled))
        })
    }
}
