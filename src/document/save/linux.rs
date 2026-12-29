use std::{
    ffi::CStr,
    fs::{self, File},
    io,
    os::fd::AsRawFd,
};

const ACCESS: &CStr = c"system.posix_acl_access";

fn overflow_id(path: &str) -> io::Result<u32> {
    fs::read_to_string(path)?
        .trim()
        .parse()
        .map_err(io::Error::other)
}

pub(super) fn check_ids(uid: u32, gid: u32) -> io::Result<()> {
    if uid == overflow_id("/proc/sys/kernel/overflowuid")?
        || gid == overflow_id("/proc/sys/kernel/overflowgid")?
    {
        return Err(io::Error::other(
            "Cannot identify destination owner or group unambiguously",
        ));
    }
    Ok(())
}

fn check_acl_principals(bytes: &[u8]) -> io::Result<()> {
    // Linux POSIX ACL xattr v2 has an LE version followed by 8-byte entries.
    // Only ACL_USER and ACL_GROUP have a numeric principal. An unmappable
    // principal may be presented as -1, which is normal for the other tags.
    let (entries, remainder) = bytes.get(4..).unwrap_or_default().as_chunks::<8>();
    if bytes.get(..4) != Some(&2u32.to_le_bytes()) || !remainder.is_empty() {
        return Err(io::Error::other("Invalid POSIX access ACL format"));
    }
    for entry in entries {
        let tag = u16::from_le_bytes([entry[0], entry[1]]);
        let id = u32::from_le_bytes([entry[4], entry[5], entry[6], entry[7]]);
        if matches!(tag, 2 | 8) && id == u32::MAX {
            return Err(io::Error::other(
                "Cannot identify named POSIX ACL principal",
            ));
        }
    }
    Ok(())
}

fn get(file: &File, name: &CStr, value: &mut [u8]) -> io::Result<usize> {
    // SAFETY: fd and attribute name are live; the kernel may write at most
    // value.len() bytes, or query the size when it is zero.
    let size = unsafe {
        libc::fgetxattr(
            file.as_raw_fd(),
            name.as_ptr(),
            value.as_mut_ptr().cast(),
            value.len(),
        )
    };
    if size < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(size as usize)
    }
}

pub(super) fn read(file: &File) -> io::Result<Option<Vec<u8>>> {
    for name in [c"system.nfs4_acl", c"system.richacl", c"system.cifs_acl"] {
        match get(file, name, &mut []) {
            Ok(_) => {
                return Err(io::Error::other(
                    "Cannot preserve this filesystem's access ACL",
                ));
            }
            Err(e) if matches!(e.raw_os_error(), Some(libc::ENODATA | libc::EOPNOTSUPP)) => {}
            Err(e) => return Err(e),
        }
    }
    let size = match get(file, ACCESS, &mut []) {
        Err(e) if e.raw_os_error() == Some(libc::ENODATA) => return Ok(None),
        result => result?,
    };
    if size == 0 || size > 65536 {
        return Err(io::Error::other("Invalid POSIX access ACL size"));
    }
    let mut bytes = vec![0; size];
    if get(file, ACCESS, &mut bytes)? != size {
        return Err(io::Error::other("Destination access ACL changed"));
    }
    check_acl_principals(&bytes)?;
    Ok(Some(bytes))
}

pub(super) fn apply(file: &File, acl: Option<&[u8]>) -> io::Result<()> {
    if read(file)?.as_deref() == acl {
        return Ok(());
    }
    // SAFETY: the borrowed bytes and NUL-terminated name cover the call.
    let result = unsafe {
        match acl {
            Some(bytes) => libc::fsetxattr(
                file.as_raw_fd(),
                ACCESS.as_ptr(),
                bytes.as_ptr().cast(),
                bytes.len(),
                0,
            ),
            None => libc::fremovexattr(file.as_raw_fd(), ACCESS.as_ptr()),
        }
    };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_ambiguous_file_and_named_acl_owners_and_groups() {
        let uid = overflow_id("/proc/sys/kernel/overflowuid").unwrap();
        let gid = overflow_id("/proc/sys/kernel/overflowgid").unwrap();
        assert!(check_ids(uid, 1000).is_err());
        assert!(check_ids(1000, gid).is_err());
        for (tag, id, accepted) in [
            (1u16, u32::MAX, true),
            (2, 65534, true),
            (8, 65534, true),
            (2, u32::MAX, false),
            (8, u32::MAX, false),
            (2, 12345, true),
        ] {
            let mut bytes = 2u32.to_le_bytes().to_vec();
            bytes.extend_from_slice(&tag.to_le_bytes());
            bytes.extend_from_slice(&4u16.to_le_bytes());
            bytes.extend_from_slice(&id.to_le_bytes());
            assert_eq!(check_acl_principals(&bytes).is_ok(), accepted);
        }
    }
}
