//! Printing and PDF export. The document is rendered from HTML by Microsoft
//! Edge, which is part of Windows, run without a window. Printing draws the
//! pages of that PDF, so paper and PDF match.

use std::mem::{size_of, zeroed};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use windows::core::PCWSTR;
use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
use windows::Graphics::Imaging::BitmapEncoder;
use windows::Storage::Streams::{DataReader, DataWriter, InMemoryRandomAccessStream};
use windows::Win32::Foundation::{GetLastError, GlobalFree, ERROR_CANCELLED, HGLOBAL};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::Xps::{AbortDoc, EndDoc, EndPage, StartDocW, StartPage, DOCINFOW};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
use windows::Win32::UI::Controls::Dialogs::*;

use rustmark_core::export;

use crate::win::*;

const A4: (f64, f64) = (8.268, 11.693);
/// Finer printers gain nothing visible and need far more memory.
const MAX_DPI: f64 = 300.0;
const TIMEOUT: Duration = Duration::from_secs(60);
/// How long Edge may take to start work after the program that was run exits.
const HANDOVER: Duration = Duration::from_secs(10);

fn edge() -> Option<PathBuf> {
    ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"]
        .iter()
        .filter_map(std::env::var_os)
        .map(|d| PathBuf::from(d).join(r"Microsoft\Edge\Application\msedge.exe"))
        .find(|p| p.is_file())
}

/// Renders a page to PDF. `page` is given the URL it will be loaded from.
pub fn html_to_pdf(page: impl FnOnce(&str) -> String) -> Result<Vec<u8>, String> {
    static JOB: AtomicUsize = AtomicUsize::new(0);
    let edge = edge().ok_or("Printing and PDF export need Microsoft Edge, which was not found.")?;
    let dir = std::env::temp_dir().join(format!("rustmark-print-{}-{}", std::process::id(), JOB.fetch_add(1, Ordering::Relaxed)));
    let result = run(&edge, &dir, page);
    // Edge can hold its profile for a moment after it has exited.
    for _ in 0..20 {
        if std::fs::remove_dir_all(&dir).is_ok() || !dir.exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    result
}

fn run(edge: &Path, dir: &Path, page: impl FnOnce(&str) -> String) -> Result<Vec<u8>, String> {
    let fail = |e: std::io::Error| format!("The document could not be prepared for printing.\n\n{e}");
    std::fs::create_dir_all(dir).map_err(fail)?;
    let (html, pdf) = (dir.join("page.html"), dir.join("page.pdf"));
    let url = export::file_url(&html.to_string_lossy());
    std::fs::write(&html, page(&url)).map_err(fail)?;
    let flag = |name: &str, value: &Path| {
        let mut a = std::ffi::OsString::from(name);
        a.push(value);
        a
    };
    let mut child = Command::new(edge)
        .args(["--headless", "--disable-gpu", "--no-first-run", "--disable-extensions", "--no-pdf-header-footer"])
        .arg(flag("--user-data-dir=", &dir.join("profile")))
        .arg(flag("--print-to-pdf=", &pdf))
        .arg(&url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(fail)?;
    // Recent versions hand the work to another process and exit at once. Edge
    // keeps this file in its profile for as long as it is really running.
    let lock = dir.join("profile").join("lockfile");
    let start = Instant::now();
    let (mut exited, mut started) = (None, false);
    loop {
        if exited.is_none() {
            exited = child.try_wait().map_err(fail)?.map(|status| (Instant::now(), status.success()));
        }
        let running = lock.exists();
        started |= running;
        if let Some((at, success)) = exited {
            if !running && (started || !success || pdf.exists() || at.elapsed() > HANDOVER) {
                break;
            }
        }
        if start.elapsed() > TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Microsoft Edge took too long to lay out the document.".into());
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    std::fs::read(&pdf)
        .ok()
        .filter(|b| b.starts_with(b"%PDF"))
        .ok_or_else(|| "Microsoft Edge did not produce a PDF. A company policy may block its headless mode.".into())
}

/// The paper size of a printer, in inches.
pub fn paper(hdc: HDC) -> (f64, f64) {
    let cap = |i: GET_DEVICE_CAPS_INDEX| f64::from(unsafe { GetDeviceCaps(Some(hdc), i) });
    let (w, h) = (cap(PHYSICALWIDTH) / cap(LOGPIXELSX), cap(PHYSICALHEIGHT) / cap(LOGPIXELSY));
    if w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0 {
        (w, h)
    } else {
        A4
    }
}

/// The paper chosen in Page Setup or the print dialog, or else that of the
/// default printer. The arguments are the dialogs' global handles.
pub fn chosen_paper(devmode: usize, devnames: usize) -> (f64, f64) {
    let handle = |v: usize| HGLOBAL(v as *mut _);
    unsafe {
        if devnames != 0 {
            let names = GlobalLock(handle(devnames)) as *const u16;
            if names.is_null() {
                return A4;
            }
            // DEVNAMES: offsets, in characters, of the driver and device names.
            let driver = PCWSTR(names.add(usize::from(*names)));
            let device = PCWSTR(names.add(usize::from(*names.add(1))));
            let mode = if devmode != 0 { GlobalLock(handle(devmode)) as *const DEVMODEW } else { std::ptr::null() };
            let hdc = CreateDCW(driver, device, PCWSTR::null(), (!mode.is_null()).then_some(mode));
            if !mode.is_null() {
                let _ = GlobalUnlock(handle(devmode));
            }
            let _ = GlobalUnlock(handle(devnames));
            return used(hdc);
        }
        let mut pd: PRINTDLGW = zeroed();
        pd.lStructSize = size_of::<PRINTDLGW>() as u32;
        pd.Flags = PD_RETURNDEFAULT | PD_RETURNDC;
        if !PrintDlgW(&mut pd).as_bool() {
            return A4;
        }
        for h in [pd.hDevMode, pd.hDevNames] {
            if !h.is_invalid() {
                let _ = GlobalFree(Some(h));
            }
        }
        used(pd.hDC)
    }
}

fn used(hdc: HDC) -> (f64, f64) {
    if hdc.is_invalid() {
        return A4;
    }
    let size = paper(hdc);
    unsafe {
        let _ = DeleteDC(hdc);
    }
    size
}

/// Draws each page of the PDF as a bitmap file and hands it on.
fn rasterise(pdf: &[u8], width: u32, pages: &mpsc::SyncSender<Vec<u8>>) -> windows::core::Result<()> {
    let input = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&input)?;
    writer.WriteBytes(pdf)?;
    writer.StoreAsync()?.get()?;
    writer.DetachStream()?;
    input.Seek(0)?;
    let doc = PdfDocument::LoadFromStreamAsync(&input)?.get()?;
    for i in 0..doc.PageCount()? {
        let page = doc.GetPage(i)?;
        let size = page.Size()?;
        let options = PdfPageRenderOptions::new()?;
        options.SetDestinationWidth(width)?;
        options.SetDestinationHeight((width as f32 * size.Height / size.Width).round() as u32)?;
        options.SetBitmapEncoderId(BitmapEncoder::BmpEncoderId()?)?;
        let out = InMemoryRandomAccessStream::new()?;
        page.RenderWithOptionsToStreamAsync(&out, &options)?.get()?;
        let len = out.Size()? as u32;
        let reader = DataReader::CreateDataReader(&out.GetInputStreamAt(0)?)?;
        reader.LoadAsync(len)?.get()?;
        let mut bytes = vec![0; len as usize];
        reader.ReadBytes(&mut bytes)?;
        if pages.send(bytes).is_err() {
            break;
        }
    }
    Ok(())
}

/// Draws a BMP file over the whole sheet.
unsafe fn draw(hdc: HDC, bmp: &[u8]) -> bool {
    const FILE_HEADER: usize = 14;
    if bmp.len() < FILE_HEADER + size_of::<BITMAPINFOHEADER>() {
        return false;
    }
    let bits = u32::from_le_bytes([bmp[10], bmp[11], bmp[12], bmp[13]]) as usize;
    // Copied out because the file header leaves the rest unaligned.
    let mut info = vec![0u32; bits.saturating_sub(FILE_HEADER).div_ceil(4)];
    if bits > bmp.len() || info.len() * 4 < size_of::<BITMAPINFOHEADER>() {
        return false;
    }
    std::ptr::copy_nonoverlapping(bmp[FILE_HEADER..].as_ptr(), info.as_mut_ptr() as *mut u8, bits - FILE_HEADER);
    let info = info.as_ptr() as *const BITMAPINFO;
    let header = &(*info).bmiHeader;
    let cap = |i: GET_DEVICE_CAPS_INDEX| GetDeviceCaps(Some(hdc), i);
    SetStretchBltMode(hdc, HALFTONE);
    let lines = StretchDIBits(
        hdc,
        -cap(PHYSICALOFFSETX),
        -cap(PHYSICALOFFSETY),
        cap(PHYSICALWIDTH),
        cap(PHYSICALHEIGHT),
        0,
        0,
        header.biWidth,
        header.biHeight.abs(),
        Some(bmp[bits..].as_ptr() as *const _),
        info,
        DIB_RGB_COLORS,
        SRCCOPY,
    );
    lines != 0
}

/// Prints a PDF. `output` writes the job to a file.
pub fn pdf_on(hdc: HDC, title: &str, pdf: Vec<u8>, output: Option<&Path>) -> Result<(), String> {
    let name = wide(title);
    let out = output.map(|p| wide(&p.to_string_lossy()));
    let cap = |i: GET_DEVICE_CAPS_INDEX| f64::from(unsafe { GetDeviceCaps(Some(hdc), i) });
    let width = cap(PHYSICALWIDTH).min(paper(hdc).0 * MAX_DPI).round().max(1.0) as u32;
    // WinRT waits on its own thread, away from the window's message queue.
    // One page is in flight at a time.
    let (send, pages) = mpsc::sync_channel(1);
    let worker = std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        rasterise(&pdf, width, &send)
    });
    let printed = unsafe {
        let di = DOCINFOW {
            cbSize: size_of::<DOCINFOW>() as i32,
            lpszDocName: pw(&name),
            lpszOutput: out.as_ref().map_or(PCWSTR::null(), |o| pw(o)),
            ..zeroed()
        };
        if StartDocW(hdc, &di) <= 0 {
            // "Print to PDF" asks for a file name here; cancelling is no error.
            if GetLastError() == ERROR_CANCELLED {
                return Ok(());
            }
            return Err("The print job could not be started.".into());
        }
        let mut count = 0;
        let mut ok = true;
        for page in &pages {
            ok = StartPage(hdc) > 0 && draw(hdc, &page) && EndPage(hdc) > 0;
            if !ok {
                break;
            }
            count += 1;
        }
        // Unblocks the worker if printing stopped early.
        drop(pages);
        let rendered = matches!(worker.join(), Ok(Ok(())));
        if ok && rendered && count > 0 {
            EndDoc(hdc) > 0
        } else {
            AbortDoc(hdc);
            false
        }
    };
    printed.then_some(()).ok_or_else(|| "Printing failed before the document was complete.".into())
}
