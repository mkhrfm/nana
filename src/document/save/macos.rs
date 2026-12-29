use std::{ffi::c_void, fs::File, io, os::fd::AsRawFd, ptr::NonNull};

// Darwin <sys/acl.h>. acl_get_fd, acl_copy_int and acl_init each return an
// allocation owned by the caller. Only acl_free may release these objects.
unsafe extern "C" {
    fn acl_get_fd(fd: libc::c_int) -> *mut c_void;
    fn acl_set_fd(fd: libc::c_int, acl: *mut c_void) -> libc::c_int;
    fn acl_init(count: libc::c_int) -> *mut c_void;
    fn acl_size(acl: *mut c_void) -> isize;
    fn acl_copy_ext(buf: *mut c_void, acl: *mut c_void, size: isize) -> isize;
    fn acl_copy_int(buf: *const c_void) -> *mut c_void;
    fn acl_free(acl: *mut c_void) -> libc::c_int;
}

struct NativeAcl(NonNull<c_void>);
impl Drop for NativeAcl {
    fn drop(&mut self) {
        // SAFETY: this wrapper owns exactly one native ACL.
        unsafe { acl_free(self.0.as_ptr()) };
    }
}

pub(super) fn read(file: &File) -> io::Result<Option<Vec<u8>>> {
    // SAFETY: file owns the live descriptor for the duration of the call.
    let Some(acl) = NonNull::new(unsafe { acl_get_fd(file.as_raw_fd()) }) else {
        let error = io::Error::last_os_error();
        return if error.raw_os_error() == Some(libc::ENOENT) {
            Ok(None)
        } else {
            Err(error)
        };
    };
    let acl = NativeAcl(acl);
    // SAFETY: the object remains owned until encoding completes.
    let len = unsafe { acl_size(acl.0.as_ptr()) };
    if len < 0 {
        return Err(io::Error::last_os_error());
    }
    let mut bytes = vec![0; len as usize];
    // SAFETY: the buffer has the size reported for this same native object.
    if unsafe { acl_copy_ext(bytes.as_mut_ptr().cast(), acl.0.as_ptr(), len) } != len {
        return Err(io::Error::last_os_error());
    }
    Ok(Some(bytes))
}

pub(super) fn apply(file: &File, bytes: Option<&[u8]>) -> io::Result<()> {
    if read(file)?.as_deref() == bytes {
        return Ok(());
    }
    // SAFETY: caller supplies only complete external ACLs produced by read()
    // from an OS descriptor; no user-provided byte string enters this API.
    let native = unsafe {
        match bytes {
            Some(bytes) => acl_copy_int(bytes.as_ptr().cast()),
            None => acl_init(0),
        }
    };
    let acl = NativeAcl(NonNull::new(native).ok_or_else(io::Error::last_os_error)?);
    // SAFETY: both the file and ACL remain live for this call.
    if unsafe { acl_set_fd(file.as_raw_fd(), acl.0.as_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
