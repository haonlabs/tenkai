// Modified for Tenkai (2026): rebrand from LOKA. Original: LOKA by Aufa Nirsad.
//! Windows streamed drag: an OLE data object of virtual files (`CFSTR_FILEDESCRIPTORW`, folders first, plus
//! one `CFSTR_FILECONTENTS` IStream per file) whose reads wait for bytes still being received. It is
//! async-capable, so Explorer copies on its own thread after the drop instead of inside `DoDragDrop`.

use super::{Growing, OverlayWindow};
use crate::{
    kvm,
    network::transfer::Promised,
    platform::{drag_finished, drag_started, emergency_restore},
};
use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    ffi::c_void,
    mem::ManuallyDrop,
    path::PathBuf,
    time::{Duration, Instant},
};
use windows::{
    core::{implement, Interface, Ref, BOOL, HRESULT},
    Win32::{
        Foundation::*,
        Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL},
        System::{
            Com::*,
            Memory::*,
            Ole::*,
            SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS},
            Threading::AttachThreadInput,
        },
        UI::Shell::*,
    },
};
use windows_sys::Win32::{
    System::Threading::GetCurrentThreadId,
    UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, GetCursorPos, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
        WS_EX_TOPMOST, WS_POPUP,
    },
};

type WinResult<T> = windows::core::Result<T>;

/// What a drag thread offers: a streamed batch (virtual files, still arriving) or complete files on disk.
enum Source {
    Streamed(u64, Vec<Promised>),
    Complete(Vec<PathBuf>),
}

/// Start a streamed drag of `files` on a thread of its own. OLE's modal drag loop must never run inside the
/// tao main-thread handler: on 2026-12-09 it stayed there after the session ended, hiding both cursors and
/// leaving the tray (Quit included) dead until End Task.
pub fn start(_window: &dyn OverlayWindow, batch: u64, files: Vec<Promised>) -> Result<(), String> {
    spawn_drag(Source::Streamed(batch, files), "streamed drag")
}

/// Start a drag of complete files (the button is already held) the same way.
pub fn start_files(_window: &dyn OverlayWindow, files: Vec<PathBuf>) -> Result<(), String> {
    spawn_drag(Source::Complete(files), "drag")
}

fn spawn_drag(source: Source, what: &'static str) -> Result<(), String> {
    // A drag either belongs to the driven session that is running now, or it is a drag coming back with the
    // cursor after a driving session ended (there is no session then). Both go on their own thread; only the
    // first must be cancelled when that session ends.
    let epoch = kvm::session_epoch();
    let belongs = kvm::driven();
    std::thread::Builder::new()
        .name("tenkai-drag".into())
        .spawn(move || unsafe { drag_on_thread(source, what, epoch, belongs) })
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// The drag thread: its own STA, its own tiny window under the cursor, and a drop source that cancels once
/// the session that started it is gone.
unsafe fn drag_on_thread(source: Source, what: &str, epoch: u64, belongs: bool) {
    let ole = OleInitialize(None).is_ok();
    let hwnd = if ole {
        make_window()
    } else {
        std::ptr::null_mut()
    };
    if !ole || hwnd.is_null() {
        journal!("{what}: OLE/window setup failed");
        emergency_restore();
        return;
    }
    // DoDragDrop must inherit the input state of the UI thread that received the injected press: this thread
    // never saw a button-down, so without sharing that input queue OLE reads the left button as up and the
    // drag drops at once (or never moves). Attach for the length of the drag only: the main thread keeps
    // pumping its own (now shared) queue, so the tray and teardown stay alive, while DoDragDrop runs here.
    let press_thread = crate::platform::main_thread();
    let attached =
        press_thread != 0 && AttachThreadInput(GetCurrentThreadId(), press_thread, true).as_bool();
    drag_started();
    journal!("{what}: started on its own thread");
    let data: IDataObject = match match source {
        Source::Streamed(batch, files) => Files::new(batch, files),
        Source::Complete(files) => Files::complete(files),
    } {
        Ok(f) => f.into(),
        Err(e) => {
            journal!("{what}: {}", e.message());
            drag_finished();
            emergency_restore();
            detach(press_thread, attached);
            DestroyWindow(hwnd);
            OleUninitialize();
            return;
        }
    };
    let source: IDropSource = DropSource {
        epoch,
        belongs,
        gone_since: Cell::new(None),
        started: Instant::now(),
    }
    .into();
    match SHDoDragDrop(Some(HWND(hwnd)), &data, &source, DROPEFFECT_COPY) {
        Ok(effect) => journal!("{what}: ended ({})", effect.0),
        Err(e) => journal!("{what}: {}", e.message()),
    }
    drag_finished();
    // With IDataObjectAsyncCapability Explorer copies on its own thread after the drop; keep this apartment
    // pumping until those reads are done (bounded, so a lost waiter cannot keep the thread forever).
    if let Ok(cap) = data.cast::<IDataObjectAsyncCapability>() {
        let until = Instant::now() + Duration::from_secs(30);
        while cap.InOperation().map(|b| b.as_bool()).unwrap_or(false) && Instant::now() < until {
            pump();
        }
    }
    detach(press_thread, attached);
    emergency_restore();
    DestroyWindow(hwnd);
    OleUninitialize();
}

/// Stop sharing the press thread's input queue.
unsafe fn detach(press_thread: u32, attached: bool) {
    if attached {
        let _ = AttachThreadInput(GetCurrentThreadId(), press_thread, false);
    }
}

/// A tiny, non-activating window at the cursor for OLE to own the drag; destroyed when the drag ends.
unsafe fn make_window() -> windows_sys::Win32::Foundation::HWND {
    let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
    let mut at = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
    GetCursorPos(&mut at);
    CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
        class.as_ptr(),
        std::ptr::null(),
        WS_POPUP,
        at.x,
        at.y,
        1,
        1,
        std::ptr::null_mut(),
        std::ptr::null_mut(),
        std::ptr::null_mut(),
        std::ptr::null(),
    )
}

/// Cancels the drag once the session that started it is over (the button state alone may never reach a stuck
/// OLE loop). A short grace lets a drop that is already in flight through.
#[implement(IDropSource)]
struct DropSource {
    epoch: u64,
    /// started while this computer was being driven: cancel as soon as that session is over
    belongs: bool,
    gone_since: Cell<Option<Instant>>,
    started: Instant,
}

#[allow(non_snake_case)]
impl IDropSource_Impl for DropSource_Impl {
    fn QueryContinueDrag(&self, escape: BOOL, keys: MODIFIERKEYS_FLAGS) -> HRESULT {
        if escape.as_bool() {
            return DRAGDROP_S_CANCEL;
        }
        let up = keys.0 & MK_LBUTTON.0 == 0;
        if self.belongs && kvm::session_epoch() != self.epoch {
            let since = match self.gone_since.get() {
                Some(at) => at,
                None => {
                    let at = Instant::now();
                    self.gone_since.set(Some(at));
                    at
                }
            };
            // the session that started this drag is over: let a drop already in flight finish, but never
            // outlive it by more than 2 s even if the button state never reaches OLE
            if (up && since.elapsed() >= Duration::from_millis(150))
                || since.elapsed() >= Duration::from_secs(2)
            {
                return DRAGDROP_S_CANCEL;
            }
        }
        // A drag coming back with the cursor has no session of its own; a new session is a good time to stop it.
        if !self.belongs && kvm::session_epoch() != self.epoch {
            return DRAGDROP_S_CANCEL;
        }
        // no drag may stay modal forever, even if every button-state message is lost
        if self.started.elapsed() >= Duration::from_secs(60) {
            return DRAGDROP_S_CANCEL;
        }
        if up {
            DRAGDROP_S_DROP
        } else {
            S_OK
        }
    }

    fn GiveFeedback(&self, _: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

#[implement(IDataObject, IDataObjectAsyncCapability)]
struct Files {
    batch: u64,
    /// descriptor order: '\'-separated relative name, `None` for a folder (listed before its contents)
    items: Vec<(String, Option<Promised>)>,
    /// a drag of complete files: real absolute paths offered as `CF_HDROP` (folders keep their whole tree)
    paths: Option<Vec<PathBuf>>,
    /// keeps whatever else targets and the drag image helper set (`SetData`)
    inner: IDataObject,
    descriptor: u16,
    contents: u16,
    busy: Cell<bool>,
}

impl Files {
    fn new(batch: u64, files: Vec<Promised>) -> WinResult<Self> {
        let (mut items, mut dirs) = (Vec::new(), HashSet::new());
        for f in files {
            let parts: Vec<&str> = f.name.split('/').collect();
            for i in 1..parts.len() {
                let dir = parts[..i].join("\\");
                if dirs.insert(dir.clone()) {
                    items.push((dir, None));
                }
            }
            items.push((f.name.replace('/', "\\"), Some(f)));
        }
        let cf = |name: windows::core::PCWSTR| unsafe {
            windows_sys::Win32::System::DataExchange::RegisterClipboardFormatW(name.0) as u16
        };
        Ok(Self {
            batch,
            items,
            paths: None,
            inner: unsafe { SHCreateDataObject(None, None, None)? },
            descriptor: cf(CFSTR_FILEDESCRIPTORW),
            contents: cf(CFSTR_FILECONTENTS),
            busy: Cell::new(false),
        })
    }

    /// Complete files (already on disk): offer the real paths, so Explorer copies files and whole folders
    /// itself. Virtual descriptors turned a folder root into a 0-byte file and were refused by apps that only
    /// take real paths.
    fn complete(paths: Vec<PathBuf>) -> WinResult<Self> {
        let cf = |name: windows::core::PCWSTR| unsafe {
            windows_sys::Win32::System::DataExchange::RegisterClipboardFormatW(name.0) as u16
        };
        Ok(Self {
            batch: 0,
            items: Vec::new(),
            paths: Some(paths),
            inner: unsafe { SHCreateDataObject(None, None, None)? },
            descriptor: cf(CFSTR_FILEDESCRIPTORW),
            contents: cf(CFSTR_FILECONTENTS),
            busy: Cell::new(false),
        })
    }

    fn is(f: &FORMATETC, cf: u16, tymed: TYMED) -> bool {
        f.cfFormat == cf && f.tymed & tymed.0 as u32 != 0
    }

    /// `CF_HDROP`: DROPFILES header, then every path NUL-terminated, then an extra NUL (`fWide` = UTF-16).
    fn hdrop(&self) -> WinResult<HGLOBAL> {
        let list = drop_list(self.paths.as_deref().unwrap_or_default());
        let head = std::mem::size_of::<DROPFILES>();
        unsafe {
            let h = GlobalAlloc(GHND, head + list.len() * 2)?;
            let p = GlobalLock(h) as *mut u8;
            if p.is_null() {
                return Err(E_OUTOFMEMORY.into());
            }
            (p as *mut DROPFILES).write_unaligned(DROPFILES {
                pFiles: head as u32,
                pt: POINT { x: 0, y: 0 },
                fNC: BOOL(0),
                fWide: BOOL(1),
            });
            std::ptr::copy_nonoverlapping(list.as_ptr(), p.add(head).cast::<u16>(), list.len());
            let _ = GlobalUnlock(h);
            Ok(h)
        }
    }

    /// FILEGROUPDESCRIPTORW: item count, then one descriptor per item (packed).
    fn descriptors(&self) -> WinResult<HGLOBAL> {
        let one = std::mem::size_of::<FILEDESCRIPTORW>();
        unsafe {
            let h = GlobalAlloc(GHND, 4 + self.items.len() * one)?;
            let p = GlobalLock(h) as *mut u8;
            if p.is_null() {
                return Err(E_OUTOFMEMORY.into());
            }
            (p as *mut u32).write_unaligned(self.items.len() as u32);
            for (i, (name, file)) in self.items.iter().enumerate() {
                let mut cfilename = [0u16; 260]; // transfer bounds names to 259 units: the NUL stays
                for (d, c) in cfilename.iter_mut().zip(name.encode_utf16()) {
                    *d = c;
                }
                let size = file.as_ref().map_or(0, |f| f.size);
                let d = FILEDESCRIPTORW {
                    dwFlags: (FD_ATTRIBUTES.0 | FD_FILESIZE.0 | FD_PROGRESSUI.0 | FD_UNICODE.0)
                        as u32,
                    dwFileAttributes: if file.is_some() {
                        FILE_ATTRIBUTE_NORMAL.0
                    } else {
                        FILE_ATTRIBUTE_DIRECTORY.0
                    },
                    nFileSizeHigh: (size >> 32) as u32,
                    nFileSizeLow: size as u32,
                    cFileName: cfilename,
                    ..Default::default()
                };
                (p.add(4 + i * one) as *mut FILEDESCRIPTORW).write_unaligned(d);
            }
            let _ = GlobalUnlock(h);
            Ok(h)
        }
    }
}

/// The `CF_HDROP` file list: each path UTF-16 with a NUL, then the list's final NUL.
fn drop_list(paths: &[PathBuf]) -> Vec<u16> {
    let mut list = Vec::new();
    for path in paths {
        list.extend(std::os::windows::ffi::OsStrExt::encode_wide(
            path.as_os_str(),
        ));
        list.push(0);
    }
    list.push(0);
    list
}

#[allow(non_snake_case)]
impl IDataObject_Impl for Files_Impl {
    fn GetData(&self, pformatetcin: *const FORMATETC) -> WinResult<STGMEDIUM> {
        let f = unsafe { pformatetcin.as_ref() }.ok_or(E_INVALIDARG)?;
        if self.paths.is_some() {
            if Files::is(f, CF_HDROP.0, TYMED_HGLOBAL) {
                return Ok(STGMEDIUM {
                    tymed: TYMED_HGLOBAL.0 as u32,
                    u: STGMEDIUM_0 {
                        hGlobal: self.hdrop()?,
                    },
                    pUnkForRelease: ManuallyDrop::new(None),
                });
            }
            return unsafe { self.inner.GetData(pformatetcin) };
        }
        if Files::is(f, self.descriptor, TYMED_HGLOBAL) {
            return Ok(STGMEDIUM {
                tymed: TYMED_HGLOBAL.0 as u32,
                u: STGMEDIUM_0 {
                    hGlobal: self.descriptors()?,
                },
                pUnkForRelease: ManuallyDrop::new(None),
            });
        }
        if Files::is(f, self.contents, TYMED_ISTREAM) {
            let file = usize::try_from(f.lindex)
                .ok()
                .and_then(|i| self.items.get(i)?.1.as_ref())
                .ok_or(DV_E_LINDEX)?;
            let stream: IStream = Stream(RefCell::new(Growing::new(self.batch, file))).into();
            return Ok(STGMEDIUM {
                tymed: TYMED_ISTREAM.0 as u32,
                u: STGMEDIUM_0 {
                    pstm: ManuallyDrop::new(Some(stream)),
                },
                pUnkForRelease: ManuallyDrop::new(None),
            });
        }
        unsafe { self.inner.GetData(pformatetcin) }
    }

    fn GetDataHere(&self, _: *const FORMATETC, _: *mut STGMEDIUM) -> WinResult<()> {
        Err(DV_E_FORMATETC.into())
    }

    fn QueryGetData(&self, pformatetc: *const FORMATETC) -> HRESULT {
        let Some(f) = (unsafe { pformatetc.as_ref() }) else {
            return E_INVALIDARG;
        };
        if self.paths.is_some() && Files::is(f, CF_HDROP.0, TYMED_HGLOBAL) {
            return S_OK;
        }
        if self.paths.is_none()
            && (Files::is(f, self.descriptor, TYMED_HGLOBAL)
                || Files::is(f, self.contents, TYMED_ISTREAM))
        {
            S_OK
        } else {
            unsafe { self.inner.QueryGetData(pformatetc) }
        }
    }

    fn GetCanonicalFormatEtc(&self, _: *const FORMATETC, pformatetcout: *mut FORMATETC) -> HRESULT {
        if let Some(out) = unsafe { pformatetcout.as_mut() } {
            out.ptd = std::ptr::null_mut();
        }
        E_NOTIMPL
    }

    fn SetData(
        &self,
        pformatetc: *const FORMATETC,
        pmedium: *const STGMEDIUM,
        frelease: BOOL,
    ) -> WinResult<()> {
        unsafe { self.inner.SetData(pformatetc, pmedium, frelease.as_bool()) }
    }

    fn EnumFormatEtc(&self, dwdirection: u32) -> WinResult<IEnumFORMATETC> {
        if dwdirection != DATADIR_GET.0 as u32 {
            return Err(E_NOTIMPL.into());
        }
        let fmt = |cf, tymed: TYMED| FORMATETC {
            cfFormat: cf,
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: tymed.0 as u32,
        };
        let formats = if self.paths.is_some() {
            vec![fmt(CF_HDROP.0, TYMED_HGLOBAL)]
        } else {
            vec![
                fmt(self.descriptor, TYMED_HGLOBAL),
                fmt(self.contents, TYMED_ISTREAM),
            ]
        };
        unsafe { SHCreateStdEnumFmtEtc(&formats) }
    }

    fn DAdvise(&self, _: *const FORMATETC, _: u32, _: Ref<IAdviseSink>) -> WinResult<u32> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }

    fn DUnadvise(&self, _: u32) -> WinResult<()> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }

    fn EnumDAdvise(&self) -> WinResult<IEnumSTATDATA> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }
}

#[allow(non_snake_case)]
impl IDataObjectAsyncCapability_Impl for Files_Impl {
    fn SetAsyncMode(&self, _: BOOL) -> WinResult<()> {
        Ok(())
    }
    fn GetAsyncMode(&self) -> WinResult<BOOL> {
        Ok(true.into())
    }
    fn StartOperation(&self, _: Ref<IBindCtx>) -> WinResult<()> {
        self.busy.set(true);
        Ok(())
    }
    fn InOperation(&self) -> WinResult<BOOL> {
        Ok(self.busy.get().into())
    }
    fn EndOperation(&self, _: HRESULT, _: Ref<IBindCtx>, _: u32) -> WinResult<()> {
        self.busy.set(false);
        Ok(())
    }
}

/// Read-only stream of one file still arriving.
#[implement(IStream)]
struct Stream(RefCell<Growing>);

/// Wait ~15 ms while still serving window messages and COM calls: Explorer's reads arrive on our UI
/// (STA) thread, which must not freeze for the length of a transfer.
fn pump() {
    // our own process handle is never signaled while we run: a pure timed wait
    let me = HANDLE(unsafe { windows_sys::Win32::System::Threading::GetCurrentProcess() });
    let r = unsafe {
        CoWaitForMultipleHandles(
            (COWAIT_DISPATCH_WINDOW_MESSAGES.0 | COWAIT_DISPATCH_CALLS.0) as u32,
            15,
            &[me],
        )
    };
    if r.is_err_and(|e| e.code() != RPC_S_CALLPENDING) {
        std::thread::sleep(std::time::Duration::from_millis(15)); // not a COM thread
    }
}

#[allow(non_snake_case)]
impl ISequentialStream_Impl for Stream_Impl {
    fn Read(&self, pv: *mut c_void, cb: u32, pcbread: *mut u32) -> HRESULT {
        // pumping inside a read can re-enter it
        let Ok(mut g) = self.0.try_borrow_mut() else {
            return E_UNEXPECTED;
        };
        if pv.is_null() {
            return STG_E_INVALIDPOINTER;
        }
        let buf = unsafe { std::slice::from_raw_parts_mut(pv as *mut u8, cb as usize) };
        let mut done = 0;
        // fill the whole buffer: some readers take a short read for the end of the file
        while done < buf.len() {
            match g.try_read(&mut buf[done..]) {
                Some(Ok(0)) => break,
                Some(Ok(n)) => done += n,
                Some(Err(e)) => {
                    journal!("streamed drag: {e}");
                    return STG_E_READFAULT;
                }
                None => pump(),
            }
        }
        if let Some(read) = unsafe { pcbread.as_mut() } {
            *read = done as u32;
        }
        if done < buf.len() {
            S_FALSE
        } else {
            S_OK
        }
    }

    fn Write(&self, _: *const c_void, _: u32, _: *mut u32) -> HRESULT {
        STG_E_ACCESSDENIED
    }
}

#[allow(non_snake_case)]
impl IStream_Impl for Stream_Impl {
    fn Seek(
        &self,
        dlibmove: i64,
        dworigin: STREAM_SEEK,
        plibnewposition: *mut u64,
    ) -> WinResult<()> {
        let mut g = self.0.try_borrow_mut().map_err(|_| E_UNEXPECTED)?;
        let from = match dworigin {
            STREAM_SEEK_SET => 0,
            STREAM_SEEK_CUR => g.pos,
            STREAM_SEEK_END => g.size,
            _ => return Err(STG_E_INVALIDFUNCTION.into()),
        };
        g.pos = from
            .checked_add_signed(dlibmove)
            .ok_or(STG_E_INVALIDFUNCTION)?;
        if let Some(out) = unsafe { plibnewposition.as_mut() } {
            *out = g.pos;
        }
        Ok(())
    }

    fn SetSize(&self, _: u64) -> WinResult<()> {
        Err(STG_E_ACCESSDENIED.into())
    }

    fn CopyTo(&self, _: Ref<IStream>, _: u64, _: *mut u64, _: *mut u64) -> WinResult<()> {
        Err(E_NOTIMPL.into())
    }

    fn Commit(&self, _: &STGC) -> WinResult<()> {
        Ok(())
    }

    fn Revert(&self) -> WinResult<()> {
        Ok(())
    }

    fn LockRegion(&self, _: u64, _: u64, _: &LOCKTYPE) -> WinResult<()> {
        Err(STG_E_INVALIDFUNCTION.into())
    }

    fn UnlockRegion(&self, _: u64, _: u64, _: u32) -> WinResult<()> {
        Err(STG_E_INVALIDFUNCTION.into())
    }

    fn Stat(&self, pstatstg: *mut STATSTG, _: &STATFLAG) -> WinResult<()> {
        let out = unsafe { pstatstg.as_mut() }.ok_or(STG_E_INVALIDPOINTER)?;
        // no name even if asked: callers then use the file descriptor's
        *out = STATSTG {
            r#type: STGTY_STREAM.0 as u32,
            cbSize: self.0.try_borrow().map_err(|_| E_UNEXPECTED)?.size,
            ..Default::default()
        };
        Ok(())
    }

    fn Clone(&self) -> WinResult<IStream> {
        Err(E_NOTIMPL.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::transfer;
    use std::io::Write;

    fn read(s: &IStream, buf: &mut [u8]) -> (HRESULT, u32) {
        let mut n = 0u32;
        let hr = unsafe {
            s.Read(
                buf.as_mut_ptr() as _,
                buf.len() as u32,
                Some(&mut n as *mut u32),
            )
        };
        (hr, n)
    }

    #[test]
    fn complete_drag_keeps_folders_and_real_paths() {
        let paths = vec![
            PathBuf::from(r"C:\recv\drag\Photos"),
            PathBuf::from(r"C:\recv\drag\a.txt"),
        ];
        let list = drop_list(&paths);
        assert_eq!(
            list.iter().filter(|&&c| c == 0).count(),
            3,
            "two paths and the list's final NUL"
        );
        let first: Vec<u16> = list.iter().copied().take_while(|&c| c != 0).collect();
        // a folder root must stay a real folder path, not become a 0-byte virtual file
        assert_eq!(String::from_utf16_lossy(&first), r"C:\recv\drag\Photos");
        assert_eq!(*list.last().unwrap(), 0);
    }

    #[test]
    fn stream_read_waits_for_arriving_bytes_and_ends_at_the_size() {
        let path = std::env::temp_dir().join(format!("tenkai-vdrag-{}", uuid::Uuid::new_v4()));
        let batch = uuid::Uuid::new_v4().as_u128() as u64;
        transfer::announce(batch);
        let file = Promised {
            name: "a.bin".into(),
            path: path.clone(),
            size: 6,
        };
        let stream: IStream = Stream(RefCell::new(Growing::new(batch, &file))).into();

        let writer = std::thread::spawn(move || {
            let mut f = std::fs::File::create(&file.path).unwrap();
            for part in [&b"ab"[..], b"cd", b"ef"] {
                std::thread::sleep(std::time::Duration::from_millis(150));
                f.write_all(part).unwrap();
            }
        });
        let started = std::time::Instant::now();
        let mut buf = [0u8; 4];
        assert_eq!(
            read(&stream, &mut buf),
            (S_OK, 4),
            "blocks until the whole buffer arrived"
        );
        assert_eq!(&buf, b"abcd");
        assert!(started.elapsed() >= std::time::Duration::from_millis(250));
        assert_eq!(
            read(&stream, &mut buf),
            (S_FALSE, 2),
            "ends at the announced size"
        );
        assert_eq!(&buf[..2], b"ef");
        assert_eq!(read(&stream, &mut buf), (S_FALSE, 0));
        writer.join().unwrap();

        // a failed transfer turns a waiting read into an error
        let gone = Promised {
            name: "b.bin".into(),
            path: path.with_extension("missing"),
            size: 1,
        };
        let stream: IStream = Stream(RefCell::new(Growing::new(batch, &gone))).into();
        let failer = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(100));
            transfer::fail(batch);
        });
        assert_eq!(read(&stream, &mut buf[..1]).0, STG_E_READFAULT);
        failer.join().unwrap();
        let _ = std::fs::remove_file(&path);
    }
}
