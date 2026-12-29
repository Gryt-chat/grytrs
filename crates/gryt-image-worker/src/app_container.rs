use std::io::{Error, Read};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation, WAIT_OBJECT_0};
use windows::Win32::Security::Isolation::{CreateAppContainerProfile, DeriveAppContainerSidFromAppContainerName};
use windows::Win32::Security::{GetTokenInformation, PSID, SECURITY_CAPABILITIES, TokenIsAppContainer};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_ACTIVE_PROCESS, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_PROCESS_MEMORY, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject, TerminateJobObject,
};
use windows::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessW, DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, GetExitCodeProcess, InitializeProcThreadAttributeList,
    LPPROC_THREAD_ATTRIBUTE_LIST, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES, PROCESS_INFORMATION, ResumeThread, STARTF_USESTDHANDLES, STARTUPINFOEXW, TerminateProcess, UpdateProcThreadAttribute,
    WaitForSingleObject,
};
use windows::core::{PCWSTR, PWSTR, w};

use crate::jail::{JAIL_MEMORY_BYTES, RunResult};

const NAME: PCWSTR = w!("Gryt.ImageJail");

pub fn inside() -> bool {
    let (mut on, mut len) = (0u32, 0u32);
    // SAFETY: a u32 out-value, as TokenIsAppContainer asks for, and -4 is what GetCurrentProcessToken() returns.
    unsafe { GetTokenInformation(HANDLE(-4isize as *mut _), TokenIsAppContainer, Some((&raw mut on).cast()), 4, &mut len) }.is_ok() && on != 0
}

fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
    s.encode_wide().chain([0]).collect()
}

// The container can only run a file its own SID may read, and nothing under the user's profile is.
fn sid(exe: &Path) -> std::io::Result<PSID> {
    static SID: OnceLock<usize> = OnceLock::new();
    if let Some(s) = SID.get() {
        return Ok(PSID(*s as *mut _));
    }
    let icacls = Path::new(&std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join(r"System32\icacls.exe");
    let granted = std::os::windows::process::CommandExt::creation_flags(std::process::Command::new(icacls).arg(exe).args(["/grant", "*S-1-15-2-1:(RX)"]), CREATE_NO_WINDOW.0).output()?;
    if !granted.status.success() {
        return Err(Error::other("couldn't let the image jail read its own program"));
    }
    // SAFETY: static names; the SID is kept for the life of the process.
    let made = unsafe { CreateAppContainerProfile(NAME, NAME, NAME, None).or_else(|_| DeriveAppContainerSidFromAppContainerName(NAME)) }?;
    Ok(PSID(*SID.get_or_init(|| made.0 as usize) as *mut _))
}

fn read_on_thread(mut from: std::io::PipeReader, max: u64) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = (&mut from).take(max).read_to_end(&mut buf);
        buf
    })
}

pub fn run(cmd: &Path, argv: &[String], input: &Path, timeout: Duration, max_bytes: usize) -> std::io::Result<RunResult> {
    let input = std::fs::File::open(input)?;
    let (out, out_child) = std::io::pipe()?;
    let (err, err_child) = std::io::pipe()?;
    let given = [HANDLE(input.as_raw_handle()), HANDLE(out_child.as_raw_handle()), HANDLE(err_child.as_raw_handle())];
    let caps = SECURITY_CAPABILITIES { AppContainerSid: sid(cmd)?, ..Default::default() };
    let mut line = wide(format!("\"{}\" {}", cmd.display(), argv.join(" ")).as_ref());
    let system = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let mut env = std::ffi::OsString::from("SystemRoot=");
    env.push(&system);
    let mut env = wide(&env);
    env.push(0);
    let mut started = PROCESS_INFORMATION::default();
    let job;
    // SAFETY: every pointer handed over lives to the end of the block, and the attribute list is sized by its own first call.
    unsafe {
        for h in given {
            SetHandleInformation(h, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT)?;
        }
        job = OwnedHandle::from_raw_handle(CreateJobObjectW(None, None)?.0);
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_ACTIVE_PROCESS | JOB_OBJECT_LIMIT_PROCESS_MEMORY | JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        limits.BasicLimitInformation.ActiveProcessLimit = 1;
        limits.ProcessMemoryLimit = JAIL_MEMORY_BYTES as usize;
        SetInformationJobObject(HANDLE(job.as_raw_handle()), JobObjectExtendedLimitInformation, (&raw const limits).cast(), size_of_val(&limits) as u32)?;
        let mut size = 0;
        let _ = InitializeProcThreadAttributeList(None, 2, None, &mut size);
        let mut room = vec![0usize; size.div_ceil(size_of::<usize>())];
        let list = LPPROC_THREAD_ATTRIBUTE_LIST(room.as_mut_ptr().cast());
        InitializeProcThreadAttributeList(Some(list), 2, None, &mut size)?;
        UpdateProcThreadAttribute(list, 0, PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES as usize, Some((&raw const caps).cast()), size_of_val(&caps), None, None)?;
        UpdateProcThreadAttribute(list, 0, PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize, Some(given.as_ptr().cast()), size_of_val(&given), None, None)?;
        let mut si = STARTUPINFOEXW { lpAttributeList: list, ..Default::default() };
        si.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        (si.StartupInfo.hStdInput, si.StartupInfo.hStdOutput, si.StartupInfo.hStdError) = (given[0], given[1], given[2]);
        let flags = EXTENDED_STARTUPINFO_PRESENT | CREATE_SUSPENDED | CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT;
        let made = CreateProcessW(PCWSTR(wide(cmd.as_os_str()).as_ptr()), Some(PWSTR(line.as_mut_ptr())), None, None, true, flags, Some(env.as_ptr().cast()), PCWSTR(wide(&system).as_ptr()), &si.StartupInfo, &mut started);
        DeleteProcThreadAttributeList(list);
        made?;
    }
    drop((input, out_child, err_child));
    // SAFETY: CreateProcessW gave us both handles, and nothing else closes them.
    let (process, thread) = unsafe { (OwnedHandle::from_raw_handle(started.hProcess.0), OwnedHandle::from_raw_handle(started.hThread.0)) };
    let (process_handle, job_handle) = (HANDLE(process.as_raw_handle()), HANDLE(job.as_raw_handle()));
    // SAFETY: handles owned above. Dropping the job on an error ends the process that never got to run.
    unsafe {
        if let Err(e) = AssignProcessToJobObject(job_handle, process_handle) {
            let _ = TerminateProcess(process_handle, 1);
            return Err(e.into());
        }
        ResumeThread(HANDLE(thread.as_raw_handle()));
    }
    let (out, err) = (read_on_thread(out, max_bytes as u64 + 1), read_on_thread(err, 4096));
    let until = Instant::now() + timeout;
    let mut timed_out = false;
    // SAFETY: both handles are owned until the end of this function.
    let code = unsafe {
        while WaitForSingleObject(process_handle, 20) != WAIT_OBJECT_0 {
            timed_out = Instant::now() >= until;
            if timed_out || (out.is_finished() && WaitForSingleObject(process_handle, 1000) != WAIT_OBJECT_0) {
                let _ = TerminateJobObject(job_handle, 1);
            }
        }
        let mut code = 1;
        GetExitCodeProcess(process_handle, &mut code)?;
        code as i32
    };
    let stdout = out.join().unwrap_or_default();
    let too_big = stdout.len() > max_bytes;
    Ok(RunResult { code: Some(code), stdout, stderr: String::from_utf8_lossy(&err.join().unwrap_or_default()).into_owned(), timed_out, too_big })
}
