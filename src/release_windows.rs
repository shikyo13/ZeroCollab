//! Inspect the registered product and switch versions in one Windows Installer transaction.
use super::*;
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::{CloseHandle, ERROR_MORE_DATA, ERROR_SUCCESS},
    System::ApplicationInstallationAndServicing::*,
};

// This is the upgrade family in installer.wxs, shared across product versions.
pub(super) const FAMILY: &str = "{476E4DBC-3BCD-4AD5-AA3A-4BE88532E690}";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn check(code: u32, what: &str) -> Result<()> {
    ensure!(
        code == ERROR_SUCCESS,
        "{what}: {}",
        std::io::Error::from_raw_os_error(code as i32)
    );
    Ok(())
}

fn field_value(mut query: impl FnMut(*mut u16, *mut u32) -> u32) -> Result<String> {
    let mut len = 0;
    let code = query([0_u16].as_mut_ptr(), &mut len);
    if code != ERROR_MORE_DATA {
        check(code, "Read installer property")?;
    }
    len += 1;
    let mut value = vec![0; len as usize];
    check(query(value.as_mut_ptr(), &mut len), "Read installer value")?;
    Ok(String::from_utf16(&value[..len as usize])?)
}

struct Handle(MSIHANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        // Each handle is thread-local and has exactly one owner.
        unsafe {
            MsiCloseHandle(self.0);
        }
    }
}

fn property(db: &Handle, key: &str) -> Result<String> {
    let mut view = Handle(0);
    let mut row = Handle(0);
    let sql = wide(&format!(
        "SELECT \x60Value\x60 FROM \x60Property\x60 WHERE \x60Property\x60 = '{key}'"
    ));
    // The view and its row live until the string has been copied.
    unsafe {
        check(
            MsiDatabaseOpenViewW(db.0, sql.as_ptr(), &mut view.0),
            "Read package properties",
        )?;
        check(MsiViewExecute(view.0, 0), "Read package")?;
        check(MsiViewFetch(view.0, &mut row.0), key)?;
        field_value(|buf, n| MsiRecordGetStringW(row.0, 1, buf, n))
    }
}

pub(super) fn inspect(path: &Path) -> Result<V> {
    let mut db = Handle(0);
    let name = wide(path.to_str().context("Invalid package path")?);
    // A null persistence mode opens the MSI database read-only.
    unsafe {
        check(
            MsiOpenDatabaseW(name.as_ptr(), null(), &mut db.0),
            "Open ZeroCollab installer",
        )?;
    }
    ensure!(
        property(&db, "ProductName")? == "ZeroCollab"
            && property(&db, "UpgradeCode")?.eq_ignore_ascii_case(FAMILY),
        "Installer is not ZeroCollab"
    );
    Ok(json!({"product":property(&db,"ProductCode")?,"version":property(&db,"ProductVersion")?}))
}

pub(super) fn installed() -> Result<(V, PathBuf)> {
    // A braced GUID has 38 UTF-16 code units plus its null terminator.
    let mut id = [0u16; 39];
    unsafe {
        check(
            MsiEnumRelatedProductsW(wide(FAMILY).as_ptr(), 0, 0, id.as_mut_ptr()),
            "Find installed ZeroCollab",
        )?;
    }
    let info = |key: &str| {
        field_value(|buf, len| unsafe {
            MsiGetProductInfoW(id.as_ptr(), wide(key).as_ptr(), buf, len)
        })
    };
    let path = PathBuf::from(info("InstallSource")?).join(info("PackageName")?);
    let identity =
        json!({"product":String::from_utf16(&id[..id.len()-1])?,"version":info("VersionString")?});
    Ok((identity, path))
}

pub(super) fn install(
    target: &Path,
    from: &V,
    rollback: bool,
    verify: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let source = wide(target.to_str().context("Invalid package path")?);
    let previous = wide(text(from, "product"));
    let mut transaction = Handle(0);
    let mut owner = null_mut();
    // This process owns only this deployment. The installer rolls both steps
    // back on failure, including a downgrade that needs the newer MSI removed.
    unsafe {
        MsiSetInternalUI(INSTALLUILEVEL_NONE, null_mut());
        check(
            MsiBeginTransactionW(
                wide("ZeroCollab").as_ptr(),
                0,
                &mut transaction.0,
                &mut owner,
            ),
            "Start installer transaction",
        )?;
        let result = (|| -> Result<()> {
            if rollback {
                check(
                    MsiConfigureProductW(
                        previous.as_ptr(),
                        INSTALLLEVEL_DEFAULT,
                        INSTALLSTATE_ABSENT,
                    ),
                    "Remove newer ZeroCollab",
                )?;
            }
            check(
                MsiInstallProductW(source.as_ptr(), wide("REBOOT=ReallySuppress").as_ptr()),
                "Install ZeroCollab",
            )?;
            verify()
        })();
        let code = MsiEndTransaction(if result.is_ok() {
            MSITRANSACTIONSTATE_COMMIT
        } else {
            MSITRANSACTIONSTATE_ROLLBACK
        });
        if !owner.is_null() {
            CloseHandle(owner);
        }
        check(code, "Finish installer transaction")?;
        result
    }
}
