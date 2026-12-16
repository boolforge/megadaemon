//! Native POSIX/Linux/Android PTY (pseudo-terminal) runner via direct C ABI syscalls.
//! Zero external crates.

use std::ffi::{CStr, CString};
use std::io;
use std::os::raw::{c_char, c_int, c_ulong, c_void};

const O_RDWR: c_int = 2;
const O_NOCTTY: c_int = 0x100;
const TIOCSCTTY: c_ulong = 0x540E;

extern "C" {
    fn posix_openpt(flags: c_int) -> c_int;
    fn grantpt(fd: c_int) -> c_int;
    fn unlockpt(fd: c_int) -> c_int;
    fn ptsname(fd: c_int) -> *const c_char;
    fn open(path: *const c_char, oflag: c_int, ...) -> c_int;
    fn close(fd: c_int) -> c_int;
    fn read(fd: c_int, buf: *mut c_void, count: usize) -> isize;
    fn fork() -> c_int;
    fn setsid() -> c_int;
    fn ioctl(fd: c_int, request: c_ulong, ...) -> c_int;
    fn dup2(oldfd: c_int, newfd: c_int) -> c_int;
    fn execvp(file: *const c_char, argv: *const *const c_char) -> c_int;
    fn waitpid(pid: c_int, status: *mut c_int, options: c_int) -> c_int;
    fn _exit(status: c_int) -> !;
}

#[derive(Debug, Clone)]
pub struct PtyOutput {
    pub exit_code: i32,
    pub output: String,
}

/// Spawns `sh -c <cmd>` inside a real POSIX pseudo-terminal and captures its output.
pub fn run_in_pty(cmd: &str) -> io::Result<PtyOutput> {
    unsafe {
        let master = posix_openpt(O_RDWR | O_NOCTTY);
        if master < 0 {
            return Err(io::Error::last_os_error());
        }
        if grantpt(master) != 0 || unlockpt(master) != 0 {
            let err = io::Error::last_os_error();
            close(master);
            return Err(err);
        }
        let slave_name_ptr = ptsname(master);
        if slave_name_ptr.is_null() {
            let err = io::Error::last_os_error();
            close(master);
            return Err(err);
        }
        let slave_name = CStr::from_ptr(slave_name_ptr).to_owned();

        let pid = fork();
        if pid < 0 {
            let err = io::Error::last_os_error();
            close(master);
            return Err(err);
        }

        if pid == 0 {
            // Child process
            close(master);
            setsid();
            let slave = open(slave_name.as_ptr(), O_RDWR);
            if slave < 0 {
                _exit(126);
            }
            ioctl(slave, TIOCSCTTY, 0);
            dup2(slave, 0);
            dup2(slave, 1);
            dup2(slave, 2);
            if slave > 2 {
                close(slave);
            }
            let sh = CString::new("sh").unwrap();
            let flag = CString::new("-c").unwrap();
            let arg = CString::new(cmd).unwrap();
            let argv = [sh.as_ptr(), flag.as_ptr(), arg.as_ptr(), std::ptr::null()];
            execvp(sh.as_ptr(), argv.as_ptr());
            _exit(127);
        }

        // Parent process: read from master PTY until EOF/EIO
        let mut buf = [0u8; 4096];
        let mut collected = Vec::new();
        loop {
            let n = read(master, buf.as_mut_ptr() as *mut c_void, buf.len());
            if n <= 0 {
                break;
            }
            collected.extend_from_slice(&buf[..n as usize]);
        }
        close(master);

        let mut status: c_int = 0;
        waitpid(pid, &mut status, 0);
        let exit_code = if (status & 0x7f) == 0 {
            (status >> 8) & 0xff
        } else {
            128 + (status & 0x7f)
        };

        Ok(PtyOutput {
            exit_code,
            output: String::from_utf8_lossy(&collected).into_owned(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_native_pty_exec() {
        let res = run_in_pty("echo native_pty_ok").expect("pty should execute");
        assert_eq!(res.exit_code, 0);
        assert!(res.output.contains("native_pty_ok"));
    }
}
