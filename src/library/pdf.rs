//! A single serialized PDFium instance. Documents borrow the backing bytes until closed.
//! No form environment or JavaScript runtime is initialized.
use anyhow::{bail, ensure, Context, Result};
use libloading::Library;
use std::{
    ffi::{c_int, c_ulong, c_void},
    ptr,
    sync::{Mutex, OnceLock},
};
type Handle = *mut c_void;
#[cfg(target_os = "windows")]
const ENGINE: &[u8] = include_bytes!("../../assets/pdfium/pdfium.dll");
#[cfg(target_os = "linux")]
const ENGINE: &[u8] = include_bytes!("../../assets/pdfium/libpdfium.so");
#[cfg(not(any(target_os = "windows", target_os = "linux")))]
const ENGINE: &[u8] = &[];
struct Engine {
    lib: Library,
    _dir: tempfile::TempDir,
}
static ENGINE_LOCK: OnceLock<Mutex<Option<Engine>>> = OnceLock::new();
struct Owned(Handle, unsafe extern "system" fn(Handle));
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe { (self.1)(self.0) }
    }
}
macro_rules! api { ($lib:expr,$name:ident,($($t:ty),*) $(-> $r:ty)?) => { *$lib.get::<unsafe extern "system" fn($($t),*) $(-> $r)?>(concat!(stringify!($name),"\0").as_bytes())? }; }
fn with_doc<T>(bytes: &[u8], work: impl FnOnce(&Library, Handle) -> Result<T>) -> Result<T> {
    ensure!(
        bytes.windows(5).take(1024).any(|w| w == b"%PDF-"),
        "PDF 헤더가 없습니다."
    );
    let mut guard = ENGINE_LOCK
        .get_or_init(|| Mutex::new(None))
        .lock()
        .map_err(|_| anyhow::anyhow!("PDF 엔진 오류"))?;
    unsafe {
        if guard.is_none() {
            ensure!(!ENGINE.is_empty(), "지원하지 않는 PDF 엔진 플랫폼");
            let dir = tempfile::tempdir()?;
            let path = dir.path().join(if cfg!(windows) {
                "pdfium.dll"
            } else {
                "libpdfium.so"
            });
            std::fs::write(&path, ENGINE)?;
            let lib = Library::new(path)?;
            api!(lib, FPDF_InitLibrary, ())();
            *guard = Some(Engine { lib, _dir: dir });
        }
        let lib = &guard.as_ref().unwrap().lib;
        let close = api!(lib, FPDF_CloseDocument, (Handle));
        let doc = api!(lib,FPDF_LoadMemDocument64,(*const c_void,usize,*const i8)->Handle)(
            bytes.as_ptr().cast(),
            bytes.len(),
            ptr::null(),
        );
        ensure!(!doc.is_null(), "PDF 열기 실패 · 손상 또는 암호 보호");
        let doc = Owned(doc, close);
        work(lib, doc.0)
    }
}
unsafe fn page(lib: &Library, doc: Handle, n: i32) -> Result<Owned> {
    let close = api!(lib, FPDF_ClosePage, (Handle));
    let p = api!(lib,FPDF_LoadPage,(Handle,c_int)->Handle)(doc, n);
    ensure!(!p.is_null(), "페이지를 열 수 없습니다.");
    Ok(Owned(p, close))
}
#[derive(Default, Debug)]
pub struct Index {
    pub sizes: Vec<(f32, f32)>,
    pub pages: Vec<String>,
    pub outline: Vec<(String, i32)>,
}
pub fn index(bytes: &[u8]) -> Result<Index> {
    with_doc(bytes, |lib, d| unsafe {
        let count = api!(lib,FPDF_GetPageCount,(Handle)->c_int)(d);
        ensure!((1..=20000).contains(&count), "지원하지 않는 페이지 수");
        let mut out = Index::default();
        let mut total = 0usize;
        for n in 0..count {
            let p = page(lib, d, n)?;
            let w = api!(lib,FPDF_GetPageWidthF,(Handle)->f32)(p.0);
            let h = api!(lib,FPDF_GetPageHeightF,(Handle)->f32)(p.0);
            ensure!(
                w.is_finite() && h.is_finite() && w > 0. && h > 0.,
                "잘못된 페이지 크기"
            );
            out.sizes.push((w, h));
            let close = api!(lib, FPDFText_ClosePage, (Handle));
            let t = api!(lib,FPDFText_LoadPage,(Handle)->Handle)(p.0);
            ensure!(!t.is_null(), "PDF 텍스트 열기 실패");
            let t = Owned(t, close);
            let count = api!(lib,FPDFText_CountChars,(Handle)->c_int)(t.0);
            ensure!((0..=4000000).contains(&count), "페이지 텍스트 한도 초과");
            let mut buf = vec![0u16; count as usize + 1];
            let got = api!(lib,FPDFText_GetText,(Handle,c_int,c_int,*mut u16)->c_int)(
                t.0,
                0,
                count,
                buf.as_mut_ptr(),
            );
            let text = String::from_utf16_lossy(&buf[..got.saturating_sub(1).max(0) as usize]);
            total += text.len();
            ensure!(total <= 128 * 1024 * 1024, "PDF 텍스트 한도 초과");
            out.pages.push(text);
        }
        let child = api!(lib,FPDFBookmark_GetFirstChild,(Handle,Handle)->Handle);
        let next = api!(lib,FPDFBookmark_GetNextSibling,(Handle,Handle)->Handle);
        let mut stack = vec![child(d, ptr::null_mut())];
        let mut seen = std::collections::HashSet::new();
        while let Some(mark) = stack.pop() {
            if mark.is_null() || !seen.insert(mark as usize) || seen.len() > 4096 {
                continue;
            }
            stack.push(next(d, mark));
            stack.push(child(d, mark));
            let title = api!(lib,FPDFBookmark_GetTitle,(Handle,*mut c_void,c_ulong)->c_ulong);
            let size = title(mark, ptr::null_mut(), 0);
            if !(2..=65536).contains(&size) {
                continue;
            }
            let mut buf = vec![0u16; size as usize / 2];
            title(mark, buf.as_mut_ptr().cast(), size);
            let dest = api!(lib,FPDFBookmark_GetDest,(Handle,Handle)->Handle)(d, mark);
            if !dest.is_null() {
                let n = api!(lib,FPDFDest_GetDestPageIndex,(Handle,Handle)->c_int)(d, dest);
                if n >= 0 {
                    out.outline
                        .push((String::from_utf16_lossy(&buf[..buf.len() - 1]), n + 1));
                }
            }
        }
        Ok(out)
    })
}
pub fn render(path: &std::path::Path, n: i32, width: u32) -> Result<eframe::egui::ColorImage> {
    let bytes = std::fs::read(path).context("PDF 원본 읽기")?;
    with_doc(&bytes, |lib, d| unsafe {
        let p = page(lib, d, n - 1)?;
        let w = api!(lib,FPDF_GetPageWidthF,(Handle)->f32)(p.0);
        let h = api!(lib,FPDF_GetPageHeightF,(Handle)->f32)(p.0);
        if !w.is_finite() || !h.is_finite() || w <= 0. || h <= 0. {
            bail!("잘못된 PDF 페이지 크기")
        }
        let scale = (width.clamp(80, 2400) as f32 / w).min(3200. / h);
        let w = (w * scale).round().max(1.) as i32;
        let h = (h * scale).round().max(1.) as i32;
        let mut pixels = vec![255u8; (w * h * 4) as usize];
        let close = api!(lib, FPDFBitmap_Destroy, (Handle));
        let b = api!(lib,FPDFBitmap_CreateEx,(c_int,c_int,c_int,*mut c_void,c_int)->Handle)(
            w,
            h,
            4,
            pixels.as_mut_ptr().cast(),
            w * 4,
        );
        ensure!(!b.is_null(), "PDF 이미지 메모리 부족");
        let b = Owned(b, close);
        api!(
            lib,
            FPDF_RenderPageBitmap,
            (Handle, Handle, c_int, c_int, c_int, c_int, c_int, c_int)
        )(b.0, p.0, 0, 0, w, h, 0, 1 | 16);
        drop(b);
        Ok(eframe::egui::ColorImage::from_rgba_unmultiplied(
            [w as usize, h as usize],
            &pixels,
        ))
    })
}

pub fn shutdown() {
    if let Some(mut guard) = ENGINE_LOCK.get().and_then(|m| m.lock().ok()) {
        if let Some(engine) = guard.take() {
            unsafe {
                if let Ok(destroy) = engine
                    .lib
                    .get::<unsafe extern "system" fn()>(b"FPDF_DestroyLibrary\0")
                {
                    destroy();
                }
            }
        }
    }
}
