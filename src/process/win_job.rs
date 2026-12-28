//! Windows Job Object helpers that kill every assigned process when closed.
//!
//! Service adapters (Apache, PHP CGI, MySQL, …) often spawn worker children.
//! Putting the root process in a job with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`
//! ensures the whole tree dies with Runtara even if quit handlers time out.

#![cfg(windows)]

use std::{
    io,
    mem::{size_of, zeroed},
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle},
    ptr,
};

type BOOL = i32;
type DWORD = u32;
type HANDLE = *mut core::ffi::c_void;

const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: DWORD = 0x0000_2000;
const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION: i32 = 9;
const PROCESS_SET_QUOTA: DWORD = 0x0100;
const PROCESS_TERMINATE: DWORD = 0x0001;
const PROCESS_QUERY_LIMITED_INFORMATION: DWORD = 0x1000;

#[repr(C)]
struct JoObjectBasicLimitInformation {
    per_process_user_time_limit: i64,
    per_job_user_time_limit: i64,
    limit_flags: DWORD,
    minimum_working_set_size: usize,
    maximum_working_set_size: usize,
    active_process_limit: DWORD,
    affinity: usize,
    priority_class: DWORD,
    scheduling_class: DWORD,
}

#[repr(C)]
struct IoCounters {
    read_operation_count: u64,
    write_operation_count: u64,
    other_operation_count: u64,
    read_transfer_count: u64,
    write_transfer_count: u64,
    other_transfer_count: u64,
}

#[repr(C)]
struct JoObjectExtendedLimitInformation {
    basic_limit_information: JoObjectBasicLimitInformation,
    io_info: IoCounters,
    process_memory_limit: usize,
    job_memory_limit: usize,
    peak_process_memory_used: usize,
    peak_job_memory_used: usize,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateJobObjectW(attributes: *mut core::ffi::c_void, name: *const u16) -> HANDLE;
    fn SetInformationJobObject(
        job: HANDLE,
        info_class: i32,
        info: *mut core::ffi::c_void,
        length: DWORD,
    ) -> BOOL;
    fn AssignProcessToJobObject(job: HANDLE, process: HANDLE) -> BOOL;
    fn TerminateJobObject(job: HANDLE, exit_code: DWORD) -> BOOL;
    fn OpenProcess(access: DWORD, inherit: BOOL, process_id: DWORD) -> HANDLE;
}

/// A job that terminates every assigned process (and their descendants) on drop.
pub struct KillOnCloseJob {
    handle: OwnedHandle,
}

impl KillOnCloseJob {
    pub fn new() -> io::Result<Self> {
        unsafe {
            let raw = CreateJobObjectW(ptr::null_mut(), ptr::null());
            if raw.is_null() {
                return Err(io::Error::last_os_error());
            }
            let handle = OwnedHandle::from_raw_handle(raw as RawHandle);
            let mut info: JoObjectExtendedLimitInformation = zeroed();
            info.basic_limit_information.limit_flags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let ok = SetInformationJobObject(
                handle.as_raw_handle() as HANDLE,
                JOB_OBJECT_EXTENDED_LIMIT_INFORMATION,
                &mut info as *mut _ as *mut core::ffi::c_void,
                size_of::<JoObjectExtendedLimitInformation>() as DWORD,
            );
            if ok == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(Self { handle })
        }
    }

    pub fn assign_pid(&self, pid: u32) -> io::Result<()> {
        unsafe {
            let process = OpenProcess(
                PROCESS_SET_QUOTA | PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION,
                0,
                pid,
            );
            if process.is_null() {
                return Err(io::Error::last_os_error());
            }
            let process = OwnedHandle::from_raw_handle(process as RawHandle);
            let ok = AssignProcessToJobObject(
                self.handle.as_raw_handle() as HANDLE,
                process.as_raw_handle() as HANDLE,
            );
            if ok == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        }
    }

    pub fn terminate(&self) -> io::Result<()> {
        unsafe {
            let ok = TerminateJobObject(self.handle.as_raw_handle() as HANDLE, 1);
            if ok == 0 {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            }
        }
    }
}

impl Drop for KillOnCloseJob {
    fn drop(&mut self) {
        // Closing the job handle with KILL_ON_JOB_CLOSE finishes any survivors.
        let _ = self.terminate();
    }
}
