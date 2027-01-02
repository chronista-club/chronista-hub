//! 小さな JSON ファイルの原子的な保存（一時ファイルへ書いて fsync → rename）。

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

use serde::{Serialize, de::DeserializeOwned};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreError(pub String);

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "store: {}", self.0)
    }
}

impl std::error::Error for StoreError {}

fn io(context: &str, path: &Path, e: impl std::fmt::Display) -> StoreError {
    StoreError(format!("{context} {}: {e}", path.display()))
}

pub(crate) fn read_json<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, StoreError> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|e| io("parse", path, e)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(io("read", path, e)),
    }
}

/// 破損 JSON の場合は元ファイルを `<name>.corrupt.<unix_secs>` へ退避し、警告を出して `Ok((None, true))` を返す。
/// 読取自体の I/O エラーはそのまま返す。
pub(crate) fn read_json_recovering<T: DeserializeOwned>(
    path: &Path,
) -> Result<(Option<T>, bool), StoreError> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((None, false)),
        Err(e) => return Err(io("read", path, e)),
    };
    match serde_json::from_slice(&bytes) {
        Ok(value) => Ok((Some(value), false)),
        Err(e) => {
            let backup = quarantine_corrupt_file(path);
            if let Some(backup) = backup {
                tracing::warn!(
                    path = %path.display(),
                    backup = %backup.display(),
                    error = %e,
                    "corrupt local JSON quarantined; starting from empty state"
                );
            } else {
                tracing::warn!(
                    path = %path.display(),
                    error = %e,
                    "corrupt local JSON could not be quarantined; starting from empty state"
                );
            }
            Ok((None, true))
        }
    }
}

fn corrupt_backup_prefix(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_string_lossy();
    Some(format!("{name}.corrupt."))
}

pub(crate) fn has_corrupt_backup(path: &Path) -> bool {
    let Some(prefix) = corrupt_backup_prefix(path) else {
        return false;
    };
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    entries
        .filter_map(|e| e.ok())
        .any(|e| e.file_name().to_string_lossy().starts_with(&prefix))
}

/// 退避失敗後にディレクトリ権限が回復した場合でも、fail-closed 状態を次回の再起動へ引き継ぐ印を残す。
pub(crate) fn ensure_corrupt_marker(path: &Path) -> Result<(), StoreError> {
    if has_corrupt_backup(path) {
        return Ok(());
    }
    if path.exists() {
        let _ = quarantine_corrupt_file(path);
        if has_corrupt_backup(path) {
            return Ok(());
        }
    }
    let Some(name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
        return Ok(());
    };
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let marker = dir.join(format!("{name}.corrupt.recovered"));
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(&marker)
        .map(|_| ())
        .map_err(|e| io("create corrupt marker", &marker, e))
}

pub(crate) fn remove_corrupt_backups(path: &Path) -> Result<(), StoreError> {
    let Some(prefix) = corrupt_backup_prefix(path) else {
        return Ok(());
    };
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(io("read dir", dir, e)),
    };
    let mut first_err: Option<StoreError> = None;
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(e) => {
                if first_err.is_none() {
                    first_err = Some(io("read dir entry", dir, e));
                }
                continue;
            }
        };
        if !entry.file_name().to_string_lossy().starts_with(&prefix) {
            continue;
        }
        let target = entry.path();
        if let Err(e) = fs::remove_file(&target)
            && e.kind() != std::io::ErrorKind::NotFound
            && first_err.is_none()
        {
            first_err = Some(io("remove", &target, e));
        }
    }
    match first_err {
        Some(err) => Err(err),
        None => Ok(()),
    }
}

fn quarantine_corrupt_file(path: &Path) -> Option<std::path::PathBuf> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let name = path.file_name()?.to_string_lossy();
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let mut candidate = dir.join(format!("{name}.corrupt.{ts}"));
    if candidate.exists() {
        candidate = dir.join(format!("{name}.corrupt.{ts}.{}", rand::random::<u64>()));
    }
    if fs::rename(path, &candidate).is_ok() {
        return Some(candidate);
    }
    if fs::copy(path, &candidate).is_ok() {
        let _ = fs::remove_file(path);
        return Some(candidate);
    }
    None
}

#[cfg(windows)]
mod win_acl {
    use std::ffi::c_void;
    use std::fs::File;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::FromRawHandle;
    use std::path::Path;
    use std::ptr;

    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_SUCCESS, GENERIC_WRITE, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
        LocalFree,
    };
    use windows_sys::Win32::Security::Authorization::{
        EXPLICIT_ACCESS_W, NO_MULTIPLE_TRUSTEE, SE_FILE_OBJECT, SET_ACCESS, SetEntriesInAclW,
        SetNamedSecurityInfoW, TRUSTEE_IS_SID, TRUSTEE_IS_USER, TRUSTEE_W,
    };
    use windows_sys::Win32::Security::{
        ACL, DACL_SECURITY_INFORMATION, GetTokenInformation, InitializeSecurityDescriptor,
        NO_INHERITANCE, PROTECTED_DACL_SECURITY_INFORMATION, SE_DACL_PROTECTED,
        SECURITY_ATTRIBUTES, SECURITY_DESCRIPTOR, SetSecurityDescriptorControl,
        SetSecurityDescriptorDacl, TOKEN_QUERY, TOKEN_USER, TokenUser,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CREATE_NEW, CreateFileW, FILE_ALL_ACCESS, FILE_ATTRIBUTE_NORMAL,
    };
    use windows_sys::Win32::System::SystemServices::SECURITY_DESCRIPTOR_REVISION;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    use super::{StoreError, io};

    struct HandleGuard(HANDLE);
    impl Drop for HandleGuard {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }

    struct AclGuard(*mut ACL);
    impl Drop for AclGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    LocalFree(self.0.cast::<c_void>());
                }
            }
        }
    }

    fn build_current_user_dacl(path: &Path) -> Result<(Vec<u64>, AclGuard), StoreError> {
        let mut raw_token: HANDLE = ptr::null_mut();
        let opened = unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut raw_token) };
        if opened == 0 {
            let code = unsafe { GetLastError() };
            return Err(io("open process token", path, format!("win32 {code}")));
        }
        let token = HandleGuard(raw_token);

        let mut needed: u32 = 0;
        unsafe {
            GetTokenInformation(token.0, TokenUser, ptr::null_mut(), 0, &mut needed);
        }
        if needed == 0 {
            let code = unsafe { GetLastError() };
            return Err(io("query token user size", path, format!("win32 {code}")));
        }

        // u64 配列でアライメントを確保してから TOKEN_USER として読む。
        let mut buf = vec![0u64; (needed as usize).div_ceil(std::mem::size_of::<u64>())];
        let ok = unsafe {
            GetTokenInformation(
                token.0,
                TokenUser,
                buf.as_mut_ptr().cast::<c_void>(),
                (buf.len() * std::mem::size_of::<u64>()) as u32,
                &mut needed,
            )
        };
        if ok == 0 {
            let code = unsafe { GetLastError() };
            return Err(io("query token user", path, format!("win32 {code}")));
        }
        let user_sid = unsafe { (*buf.as_ptr().cast::<TOKEN_USER>()).User.Sid };

        let ea = EXPLICIT_ACCESS_W {
            grfAccessPermissions: FILE_ALL_ACCESS,
            grfAccessMode: SET_ACCESS,
            grfInheritance: NO_INHERITANCE,
            Trustee: TRUSTEE_W {
                pMultipleTrustee: ptr::null_mut(),
                MultipleTrusteeOperation: NO_MULTIPLE_TRUSTEE,
                TrusteeForm: TRUSTEE_IS_SID,
                TrusteeType: TRUSTEE_IS_USER,
                ptstrName: user_sid.cast::<u16>(),
            },
        };
        let mut raw_dacl: *mut ACL = ptr::null_mut();
        let acl_err = unsafe { SetEntriesInAclW(1, &ea, ptr::null(), &mut raw_dacl) };
        if acl_err != ERROR_SUCCESS {
            return Err(io("build user DACL", path, format!("win32 {acl_err}")));
        }
        Ok((buf, AclGuard(raw_dacl)))
    }

    /// 作成時点から現在ユーザー限定の DACL を適用し、`dwShareMode = 0` で他プロセスの同時 open を防ぐ。
    pub(super) fn create_private_file(path: &Path) -> Result<File, StoreError> {
        let (_token_buf, dacl) = build_current_user_dacl(path)?;
        let mut sd = SECURITY_DESCRIPTOR::default();
        let sd_ptr = (&mut sd as *mut SECURITY_DESCRIPTOR).cast::<c_void>();
        if unsafe { InitializeSecurityDescriptor(sd_ptr, SECURITY_DESCRIPTOR_REVISION) } == 0 {
            let code = unsafe { GetLastError() };
            return Err(io(
                "init security descriptor",
                path,
                format!("win32 {code}"),
            ));
        }
        if unsafe { SetSecurityDescriptorDacl(sd_ptr, 1, dacl.0, 0) } == 0 {
            let code = unsafe { GetLastError() };
            return Err(io("set descriptor DACL", path, format!("win32 {code}")));
        }
        if unsafe { SetSecurityDescriptorControl(sd_ptr, SE_DACL_PROTECTED, SE_DACL_PROTECTED) }
            == 0
        {
            let code = unsafe { GetLastError() };
            return Err(io("protect descriptor DACL", path, format!("win32 {code}")));
        }
        let sa = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd_ptr,
            bInheritHandle: 0,
        };
        let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
        wide.push(0);
        let handle = unsafe {
            CreateFileW(
                wide.as_ptr(),
                GENERIC_WRITE,
                0,
                &sa,
                CREATE_NEW,
                FILE_ATTRIBUTE_NORMAL,
                ptr::null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            let code = unsafe { GetLastError() };
            return Err(io("create", path, format!("win32 {code}")));
        }
        // SAFETY: CreateFileW が新規の有効ハンドルを返した直後に所有権を File へ移す。
        Ok(unsafe { File::from_raw_handle(handle) })
    }

    pub(super) fn protect_file_dacl(path: &Path) -> Result<(), StoreError> {
        let (_token_buf, dacl) = build_current_user_dacl(path)?;
        let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
        wide.push(0);
        let sec_err = unsafe {
            SetNamedSecurityInfoW(
                wide.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                ptr::null_mut(),
                ptr::null_mut(),
                dacl.0,
                ptr::null_mut(),
            )
        };
        if sec_err != ERROR_SUCCESS {
            return Err(io("set user DACL", path, format!("win32 {sec_err}")));
        }
        Ok(())
    }
}

/// `private` のとき Unix では作成時点から 0600 を強制し、Windows では現在ユーザー限定の保護 DACL を適用する。
pub(crate) fn write_json_atomic<T: Serialize>(
    path: &Path,
    value: &T,
    private: bool,
) -> Result<(), StoreError> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(dir).map_err(|e| io("create dir", dir, e))?;
    let bytes = serde_json::to_vec_pretty(value).map_err(|e| io("encode", path, e))?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "store".into());
    let tmp = dir.join(format!(".{name}.{}.tmp", rand::random::<u64>()));
    let result = (|| {
        #[cfg(not(any(unix, windows)))]
        let _ = private;
        #[cfg(windows)]
        let mut file = if private {
            win_acl::create_private_file(&tmp)?
        } else {
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&tmp)
                .map_err(|e| io("create", &tmp, e))?
        };
        #[cfg(not(windows))]
        let mut file = {
            let mut options = OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            if private {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            options.open(&tmp).map_err(|e| io("create", &tmp, e))?
        };
        file.write_all(&bytes).map_err(|e| io("write", &tmp, e))?;
        file.sync_all().map_err(|e| io("sync", &tmp, e))?;
        drop(file);
        fs::rename(&tmp, path).map_err(|e| io("rename", path, e))?;
        #[cfg(unix)]
        if private {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(path, fs::Permissions::from_mode(0o600))
                .map_err(|e| io("chmod", path, e))?;
        }
        #[cfg(windows)]
        if private {
            win_acl::protect_file_dacl(path)?;
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

pub(crate) fn remove_file(path: &Path) -> Result<(), StoreError> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(io("remove", path, e)),
    }
}

#[cfg(test)]
pub(crate) fn test_dir(label: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!(
        "chronista-lobby-{label}-{}-{}",
        std::process::id(),
        rand::random::<u64>()
    ))
}
