use crate::diagnostics::log;
use std::{io, ptr, slice};
use windows_sys::Win32::{
    Foundation::{HGLOBAL, HWND},
    System::{
        DataExchange::*,
        Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
    },
};

// Unicode text only, like ait. The lease keeps the sequence check and write atomic.
const UNICODE_TEXT: u32 = 13;
struct OpenClipboardLease;

impl OpenClipboardLease {
    fn acquire(owner: HWND) -> io::Result<Self> {
        if unsafe { OpenClipboard(owner) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self)
    }

    fn read_text(&self) -> io::Result<Option<String>> {
        unsafe {
            if IsClipboardFormatAvailable(UNICODE_TEXT) == 0 {
                return Ok(None);
            }
            let handle = GetClipboardData(UNICODE_TEXT);
            if handle.is_null() {
                return Err(io::Error::last_os_error());
            }
            let units = GlobalSize(handle) / size_of::<u16>();
            let value = GlobalLock(handle).cast::<u16>();
            if value.is_null() {
                return Err(io::Error::last_os_error());
            }
            let data = slice::from_raw_parts(value, units);
            let result = data
                .iter()
                .position(|&c| c == 0)
                .map(|end| String::from_utf16_lossy(&data[..end]));
            GlobalUnlock(handle);
            result
                .map(Some)
                .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))
        }
    }

    fn write_text(&self, text: &str) -> io::Result<()> {
        let units: Vec<_> = text.encode_utf16().chain(Some(0)).collect();
        unsafe {
            let handle = GlobalAlloc(GMEM_MOVEABLE, units.len() * size_of::<u16>());
            if handle.is_null() {
                return Err(io::Error::last_os_error());
            }
            let mut memory = Memory(handle);
            let data = GlobalLock(handle).cast::<u16>();
            if data.is_null() {
                return Err(io::Error::last_os_error());
            }
            ptr::copy_nonoverlapping(units.as_ptr(), data, units.len());
            GlobalUnlock(handle);
            if EmptyClipboard() == 0 || SetClipboardData(UNICODE_TEXT, handle).is_null() {
                return Err(io::Error::last_os_error());
            }
            // Windows owns the memory after a successful SetClipboardData.
            memory.0 = ptr::null_mut();
        }
        Ok(())
    }
}

impl Drop for OpenClipboardLease {
    fn drop(&mut self) {
        unsafe { CloseClipboard() };
    }
}

struct Memory(HGLOBAL);

impl Drop for Memory {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { windows_sys::Win32::Foundation::GlobalFree(self.0) };
        }
    }
}

pub struct Paste {
    owner: HWND,
    previous: Option<String>,
    sequence: u32,
}

impl Paste {
    pub fn put(owner: HWND, text: &str) -> io::Result<Self> {
        let clip = OpenClipboardLease::acquire(owner)?;
        let previous = clip.read_text()?;
        if let Err(error) = clip.write_text(text) {
            if let Some(previous) = &previous {
                let _ = clip.write_text(previous);
            }
            return Err(error);
        }
        // Like V1, record the sequence after the write has completed. Windows
        // can advance it when CloseClipboard publishes the new contents.
        let before_close = unsafe { GetClipboardSequenceNumber() };
        drop(clip);
        let sequence = unsafe { GetClipboardSequenceNumber() };
        log(format_args!(
            "clipboard published: sequence {before_close} -> {sequence}"
        ));
        if !owns_sequence(owner, sequence) {
            log("clipboard changed while publishing; not sending or restoring");
            return Err(io::Error::other(
                "clipboard was replaced during publication",
            ));
        }
        Ok(Self {
            owner,
            previous,
            sequence,
        })
    }

    pub fn is_current(&self) -> bool {
        owns_sequence(self.owner, self.sequence)
    }
}

fn owns_sequence(owner: HWND, sequence: u32) -> bool {
    unsafe {
        GetClipboardSequenceNumber() == sequence
            && GetClipboardOwner() == owner
            && GetClipboardSequenceNumber() == sequence
    }
}

impl Drop for Paste {
    fn drop(&mut self) {
        let Some(previous) = self.previous.take() else {
            log("clipboard restore skipped: no previous Unicode text");
            return;
        };
        match OpenClipboardLease::acquire(self.owner) {
            Ok(clip) if self.is_current() => match clip.write_text(&previous) {
                Ok(()) => log("clipboard restored"),
                Err(error) => log(format_args!(
                    "clipboard restore failed: {:?}",
                    error.raw_os_error()
                )),
            },
            Ok(_) => log("clipboard restore skipped: sequence changed"),
            Err(error) => log(format_args!(
                "clipboard restore unavailable: {:?}",
                error.raw_os_error()
            )),
        }
    }
}
