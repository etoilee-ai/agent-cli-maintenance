//! Own a Windows installer tree without consuming completion notifications while probing its
//! leader. Confirmation reads the kernel's active-process count, with a bounded cleanup wait.
use std::{
    future::Future,
    io,
    mem::{size_of, size_of_val},
    os::windows::io::{AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle},
    pin::Pin,
    process::ExitStatus,
    time::Duration,
};

use process_wrap::tokio::{ChildWrapper, CommandWrap, CommandWrapper};
use windows::Win32::{
    Foundation::{ERROR_NO_MORE_FILES, HANDLE},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
        },
        JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
            JobObjectBasicAccountingInformation, JobObjectExtendedLimitInformation,
            QueryInformationJobObject, SetInformationJobObject, TerminateJobObject,
        },
        Threading::{
            CREATE_NO_WINDOW, CREATE_SUSPENDED, OpenThread, ResumeThread, THREAD_SUSPEND_RESUME,
        },
    },
};

#[derive(Debug)]
pub(crate) struct JobObject;

fn raw(handle: &OwnedHandle) -> HANDLE {
    HANDLE(handle.as_raw_handle())
}

#[allow(unsafe_code)]
fn owned(handle: HANDLE) -> OwnedHandle {
    // SAFETY: callers pass only a successful Create/Open result, transferring its one owned,
    // non-inheritable kernel handle. No other owner closes that handle.
    unsafe { OwnedHandle::from_raw_handle(handle.0) }
}

impl CommandWrapper for JobObject {
    fn pre_spawn(
        &mut self,
        command: &mut tokio::process::Command,
        _core: &CommandWrap,
    ) -> io::Result<()> {
        command.creation_flags((CREATE_NO_WINDOW | CREATE_SUSPENDED).0);
        Ok(())
    }

    #[allow(unsafe_code)]
    fn wrap_child(
        &mut self,
        inner: Box<dyn ChildWrapper>,
        _core: &CommandWrap,
    ) -> io::Result<Box<dyn ChildWrapper>> {
        let process = inner
            .process_handle()
            .ok_or_else(|| io::Error::other("installer has no process handle"))?;
        // SAFETY: both optional arguments are absent; success transfers a fresh unnamed job.
        let job = owned(unsafe { CreateJobObjectW(None, None) }.map_err(io::Error::other)?);
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: the job is live and `limits` is initialized, correctly sized and borrowed for
        // this call only. The kernel copies the structure rather than retaining its pointer.
        unsafe {
            SetInformationJobObject(
                raw(&job),
                JobObjectExtendedLimitInformation,
                std::ptr::from_ref(&limits).cast(),
                size_of_val(&limits) as u32,
            )
        }
        .map_err(io::Error::other)?;
        // SAFETY: the job and the child's borrowed process handle remain live through assignment.
        unsafe { AssignProcessToJobObject(raw(&job), HANDLE(process.as_raw_handle())) }
            .map_err(io::Error::other)?;
        // Assignment precedes the first instruction, so no descendant can escape admission.
        resume(
            inner
                .id()
                .ok_or_else(|| io::Error::other("installer has no process id"))?,
        )?;
        Ok(Box::new(JobChild { inner, job }))
    }
}

#[allow(unsafe_code)]
fn resume(pid: u32) -> io::Result<()> {
    // SAFETY: this flag takes a system-wide thread snapshot and ignores the process-id argument.
    let snapshot =
        owned(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) }.map_err(io::Error::other)?);
    let mut thread = THREADENTRY32 {
        dwSize: size_of::<THREADENTRY32>() as u32,
        ..Default::default()
    };
    // SAFETY: the live snapshot is borrowed; `thread` has the API's required size and outlives
    // every synchronous First/Next call, each of which copies into it.
    unsafe { Thread32First(raw(&snapshot), &mut thread) }.map_err(io::Error::other)?;
    let mut resumed = false;
    loop {
        if thread.th32OwnerProcessID == pid {
            let handle = owned(
                // SAFETY: opening by ID validates its existence and rights in the kernel; the
                // returned handle is owned and explicitly non-inheritable.
                unsafe { OpenThread(THREAD_SUSPEND_RESUME, false, thread.th32ThreadID) }
                    .map_err(io::Error::other)?,
            );
            // SAFETY: the owned thread handle is live and has THREAD_SUSPEND_RESUME access.
            if unsafe { ResumeThread(raw(&handle)) } == u32::MAX {
                return Err(io::Error::last_os_error());
            }
            resumed = true;
        }
        // SAFETY: the snapshot and correctly sized output structure remain live, as above.
        match unsafe { Thread32Next(raw(&snapshot), &mut thread) } {
            Ok(()) => {}
            Err(error) if error.code() == ERROR_NO_MORE_FILES.to_hresult() => break,
            Err(error) => return Err(io::Error::other(error)),
        }
    }
    if !resumed {
        return Err(io::Error::other("could not resume the installer"));
    }
    Ok(())
}

#[derive(Debug)]
struct JobChild {
    inner: Box<dyn ChildWrapper>,
    job: OwnedHandle,
}

impl JobChild {
    #[allow(unsafe_code)]
    fn active(&self) -> io::Result<u32> {
        let mut state = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        // SAFETY: this live job is queried into the matching initialized accounting structure;
        // its size and lifetime cover the synchronous copy and no length output is requested.
        unsafe {
            QueryInformationJobObject(
                Some(raw(&self.job)),
                JobObjectBasicAccountingInformation,
                std::ptr::from_mut(&mut state).cast(),
                size_of_val(&state) as u32,
                None,
            )
        }
        .map_err(io::Error::other)?;
        Ok(state.ActiveProcesses)
    }
}

impl ChildWrapper for JobChild {
    fn inner(&self) -> &dyn ChildWrapper {
        &*self.inner
    }
    fn inner_mut(&mut self) -> &mut dyn ChildWrapper {
        &mut *self.inner
    }
    fn into_inner(self: Box<Self>) -> Box<dyn ChildWrapper> {
        // Removing ownership closes the job and terminates its tree, never detaches it.
        self.inner
    }
    fn process_handle(&self) -> Option<BorrowedHandle<'_>> {
        self.inner.process_handle()
    }
    #[allow(unsafe_code)]
    fn start_kill(&mut self) -> io::Result<()> {
        // SAFETY: the owned job stays live throughout this call and contains only this install tree.
        unsafe { TerminateJobObject(raw(&self.job), 1) }.map_err(io::Error::other)
    }
    fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.inner.try_wait()
    }
    fn wait(&mut self) -> Pin<Box<dyn Future<Output = io::Result<ExitStatus>> + Send + '_>> {
        Box::pin(async {
            let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
            let status = tokio::time::timeout_at(deadline, self.inner.wait())
                .await
                .map_err(|_| {
                    io::Error::new(io::ErrorKind::TimedOut, "installer leader did not exit")
                })??;
            while self.active()? != 0 {
                if tokio::time::Instant::now() >= deadline {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "installer tree did not exit",
                    ));
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            Ok(status)
        })
    }
}

#[cfg(test)]
#[path = "windows_job_tests.rs"]
mod tests;
