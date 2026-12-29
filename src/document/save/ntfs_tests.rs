//! Windows-only failure and metadata tests. Each case owns its temporary directory.
use super::*;
use crate::document::Document;
use std::{cell::Cell, fs, process::Command};

type BeforeCheck = fn(&Path) -> io::Result<()>;
thread_local! {
    pub(in crate::document) static BEFORE_CHECK: Cell<Option<BeforeCheck>> = const { Cell::new(None) };
    pub(in crate::document) static FAIL_WRITE: Cell<bool> = const { Cell::new(false) };
    pub(in crate::document) static FAIL_SYNC: Cell<bool> = const { Cell::new(false) };
}

// Force the real WriteFile / FlushFileBuffers calls to fail on the same file.
pub(in crate::document) fn read_only_stage(file: &File) -> File {
    reopen(file, GENERIC_READ, SHARE_ALL).expect("reopen stage without write access")
}

fn fixture(case: &str) -> io::Result<platform::NtfsTestDir> {
    let root = platform::NtfsTestDir::new(case)?;
    fs::write(root.path().join("original"), b"base")?;
    Ok(root)
}

fn powershell(dir: &Path, script: &str) -> io::Result<Vec<u8>> {
    let result = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command"])
        .arg(format!("$ErrorActionPreference='Stop'; {script}"))
        .current_dir(dir)
        .output()?;
    assert!(result.status.success(), "{result:?}");
    Ok(result.stdout)
}

#[test]
fn final_check_rejects_replacement_and_claimed_new_name() -> io::Result<()> {
    let root = fixture("race")?;
    let dir = root.path();
    let path = dir.join("original");
    let mut doc = Document::open(&path)?;
    doc.replace(0..4, b"edit")?;
    fs::write(&path, b"first")?;
    let conflict = doc.external_change()?.unwrap();
    let before = fs::metadata(&path)?.modified()?;
    BEFORE_CHECK.set(Some(|path| {
        powershell(
            path.parent().unwrap(),
            r#"
            $stamp = [IO.File]::GetLastWriteTimeUtc('original')
            [IO.File]::Move('original','moved')
            [IO.File]::WriteAllText('original','other')
            [IO.File]::SetLastWriteTimeUtc('original',$stamp)
        "#,
        )?;
        Ok(())
    }));
    assert_eq!(
        doc.save_confirmed(conflict).unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    assert_eq!(fs::metadata(&path)?.modified()?, before);
    assert_eq!(fs::read(&path)?, b"other");
    assert_eq!(fs::read(dir.join("moved"))?, b"first");
    assert_eq!(doc.text(0..doc.len())?, "edit");
    BEFORE_CHECK.set(Some(|path| {
        powershell(
            path.parent().unwrap(),
            "[IO.File]::WriteAllText('new','claimed')",
        )?;
        Ok(())
    }));
    let new = dir.join("new");
    assert_eq!(
        doc.save_as_new(&new).unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    assert_eq!(fs::read(new)?, b"claimed");
    assert_eq!(doc.text(0..doc.len())?, "edit");
    assert_eq!(fs::read_dir(dir)?.count(), 3);
    Ok(())
}

#[test]
fn partial_write_and_sync_failure_allow_retry() -> io::Result<()> {
    let root = fixture("fail")?;
    let dir = root.path();
    let path = dir.join("original");
    let before = Observed::at(&path)?;
    let mut doc = Document::open(&path)?;
    doc.replace(0..4, b"edited")?;
    for fail_write in [true, false] {
        FAIL_WRITE.set(fail_write);
        // A read-only handle also fails sync. Ensure a write error stops earlier.
        FAIL_SYNC.set(true);
        assert_eq!(
            doc.save().unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
        assert!(!FAIL_WRITE.take(), "write fault was not reached");
        assert_eq!(FAIL_SYNC.take(), fail_write, "unexpected sync progress");
        assert_eq!(fs::read(&path)?, b"base");
        assert_eq!(Observed::at(&path)?, before);
        assert_eq!(doc.external_change()?, None);
        assert_eq!(doc.text(0..doc.len())?, "edited");
        assert_eq!(fs::read_dir(dir)?.count(), 1);
    }
    doc.save()?;
    assert_eq!(fs::read(&path)?, b"edited");
    Ok(())
}

#[test]
fn multiple_streams_survive_refusal_and_save_as() -> io::Result<()> {
    let root = fixture("streams")?;
    let dir = root.path();
    let path = dir.join("original");
    let streams: [(&str, &[u8]); 2] = [("metadata", b"\0\xff\r\n"), ("注記", "保存".as_bytes())];
    for (name, data) in streams {
        fs::write(dir.join(format!("original:{name}")), data)?;
    }
    let mut doc = Document::open(&path)?;
    doc.replace(0..4, b"edited")?;
    assert!(offers_save_as(&doc.save().unwrap_err()));
    assert_eq!(doc.text(0..doc.len())?, "edited");
    let copy = dir.join("copy");
    doc.save_as_new(&copy)?;
    assert_eq!(fs::read(&path)?, b"base");
    assert_eq!(fs::read(&copy)?, b"edited");
    check_streams(&File::open(copy)?)?;
    for (name, data) in streams {
        assert_eq!(fs::read(dir.join(format!("original:{name}")))?, data);
    }
    assert_eq!(fs::read_dir(dir)?.count(), 2);
    Ok(())
}

fn metadata_case(case: &str, setup: &str, confirmed: bool) -> io::Result<()> {
    let root = fixture(case)?;
    let dir = root.path();
    let path = dir.join("original");
    let initial = Access::read(&File::open(&path)?)?;
    powershell(dir, setup)?;
    let before = Access::read(&File::open(&path)?)?;
    assert!(before != initial, "metadata fixture did not change: {case}");
    let inspect = r#"
        (Get-Acl -LiteralPath original).Sddl
        icacls.exe original
        if ($LASTEXITCODE -ne 0) { throw 'icacls inspection failed' }
    "#;
    let external = powershell(dir, inspect)?;
    let mut doc = Document::open(&path)?;
    doc.replace(0..4, b"edited")?;
    let result = if confirmed {
        fs::write(&path, b"external")?;
        doc.save_confirmed(doc.external_change()?.unwrap())
    } else {
        doc.save()
    };
    match result {
        Ok(()) => {
            assert_eq!(fs::read(&path)?, b"edited");
            assert_eq!(doc.external_change()?, None);
            eprintln!("{case}: metadata preserved on overwrite");
        }
        Err(error) => {
            assert!(offers_save_as(&error), "{error}");
            let original = if confirmed { "external" } else { "base" };
            assert_eq!(fs::read(&path)?, original.as_bytes());
            assert_eq!(doc.text(0..doc.len())?, "edited");
            let copy = dir.join("copy");
            doc.save_as_new(&copy)?;
            assert_eq!(fs::read(&copy)?, b"edited");
            fs::remove_file(copy)?;
            eprintln!("{case}: protected original and saved separately: {error}");
        }
    }
    assert!(Access::read(&File::open(&path)?)? == before);
    assert_eq!(powershell(dir, inspect)?, external);
    assert_eq!(fs::read_dir(dir)?.count(), 1);
    Ok(())
}

#[test]
fn explicit_allow_and_deny_entries() -> io::Result<()> {
    let setup = r#"
        $sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
        icacls.exe original /grant ('*' + $sid + ':(F)') /deny '*S-1-5-32-546:(W)'
        if ($LASTEXITCODE -ne 0) { throw 'cannot set explicit ACL' }
        $entries = (Get-Acl -LiteralPath original).GetAccessRules($true,$false,[Security.Principal.SecurityIdentifier])
        if (!($entries | Where-Object { $_.IdentityReference.Value -eq $sid -and $_.AccessControlType -eq 'Allow' }) -or
            !($entries | Where-Object { $_.IdentityReference.Value -eq 'S-1-5-32-546' -and $_.AccessControlType -eq 'Deny' })) {
            throw 'expected explicit allow and deny entries'
        }
    "#;
    metadata_case("dacl", setup, false)?;
    metadata_case("dacl-confirmed", setup, true)
}

#[test]
fn explicit_integrity_label() -> io::Result<()> {
    let setup = r#"
        icacls.exe original /setintegritylevel L
        if ($LASTEXITCODE -ne 0) { throw 'cannot set integrity label' }
    "#;
    metadata_case("label", setup, false)?;
    metadata_case("label-confirmed", setup, true)
}
