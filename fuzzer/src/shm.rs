// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT

use std::io;
use std::ptr;
use std::slice;

/// Size of the coverage map in bytes. Must match MAP_SIZE in
/// targets/runtime/cov_runtime.c.
pub const MAP_SIZE: usize = 65536;

/// The coverage map, in System V shared memory so the target can write it.
/// Byte `g` is 1 if guard `g` ran since the last `clear`. The target finds
/// it through `DUMBFUZZ_SHM_ID`, set to `id()`.
pub struct CoverageMap {
    id: i32,
    ptr: *mut u8,
}

impl CoverageMap {
    pub fn new() -> io::Result<CoverageMap> {
        // SAFETY: plain system calls; the result is checked before use.
        let id = unsafe { libc::shmget(libc::IPC_PRIVATE, MAP_SIZE, libc::IPC_CREAT | 0o600) };
        if id < 0 {
            return Err(io::Error::last_os_error());
        }
        let ptr = unsafe { libc::shmat(id, ptr::null(), 0) };
        if ptr as isize == -1 {
            let err = io::Error::last_os_error();
            unsafe { libc::shmctl(id, libc::IPC_RMID, ptr::null_mut()) };
            return Err(err);
        }
        Ok(CoverageMap { id, ptr: ptr as *mut u8 })
    }

    pub fn id(&self) -> i32 {
        self.id
    }

    pub fn as_slice(&self) -> &[u8] {
        // SAFETY: `ptr` is a live MAP_SIZE-byte mapping until drop.
        unsafe { slice::from_raw_parts(self.ptr, MAP_SIZE) }
    }

    pub fn clear(&mut self) {
        // SAFETY: as above.
        unsafe { ptr::write_bytes(self.ptr, 0, MAP_SIZE) }
    }
}

impl Drop for CoverageMap {
    fn drop(&mut self) {
        // SAFETY: detach our mapping, then remove the segment so it does not
        // outlive the fuzzer. Errors are ignored: nothing useful to do.
        unsafe {
            libc::shmdt(self.ptr as *const libc::c_void);
            libc::shmctl(self.id, libc::IPC_RMID, ptr::null_mut());
        }
    }
}
