//! Explicit, protected owner-only DACL at creation. Check the opened handle,
//! including for imported files whose single user ACE may be inherited.

use std::fs::File;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::{addr_of_mut, null_mut};

use windows_sys::Win32::Foundation::{ERROR_SUCCESS, LocalFree};
use windows_sys::Win32::Security::Authorization::{GetSecurityInfo, SE_FILE_OBJECT};
use windows_sys::Win32::Security::{
    ACCESS_ALLOWED_ACE, ACL, ACL_REVISION, AddAccessAllowedAceEx, CONTAINER_INHERIT_ACE,
    DACL_SECURITY_INFORMATION, EqualSid, GetAce, GetSecurityDescriptorControl, GetTokenInformation,
    InitializeAcl, InitializeSecurityDescriptor, OBJECT_INHERIT_ACE, OWNER_SECURITY_INFORMATION,
    PSID, SE_DACL_PROTECTED, SECURITY_ATTRIBUTES, SECURITY_DESCRIPTOR, SECURITY_MAX_SID_SIZE,
    SetSecurityDescriptorControl, SetSecurityDescriptorDacl, SetSecurityDescriptorOwner,
    TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows_sys::Win32::Storage::FileSystem::FILE_ALL_ACCESS;
use windows_sys::Win32::System::SystemServices::{
    ACCESS_ALLOWED_ACE_TYPE, SECURITY_DESCRIPTOR_REVISION,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

use super::{CryptoError, Result};

const INHERIT: u32 = OBJECT_INHERIT_ACE | CONTAINER_INHERIT_ACE;

fn current_user<T>(operation: impl FnOnce(PSID) -> Result<T>) -> Result<T> {
    let mut token = null_mut();
    // SAFETY: the pseudo handle is borrowed. OwnedHandle closes only the real token.
    let token = unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(CryptoError::Locked);
        }
        OwnedHandle::from_raw_handle(token)
    };
    // TOKEN_USER requires pointer alignment. The SID points into this same buffer.
    let mut buffer = [0usize;
        (size_of::<TOKEN_USER>() + SECURITY_MAX_SID_SIZE as usize).div_ceil(size_of::<usize>())];
    let mut len = 0;
    // SAFETY: the aligned buffer holds TOKEN_USER and the largest possible SID.
    // The callback uses the SID synchronously while buffer is still in scope.
    let sid = unsafe {
        if GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            buffer.as_mut_ptr().cast(),
            size_of_val(&buffer) as u32,
            &mut len,
        ) == 0
        {
            return Err(CryptoError::Locked);
        }
        (*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid
    };
    operation(sid)
}

pub(super) fn with_attributes<T>(
    directory: bool,
    operation: impl FnOnce(&SECURITY_ATTRIBUTES) -> Result<T>,
) -> Result<T> {
    current_user(|sid| {
        let flags = if directory { INHERIT } else { 0 };
        let mut buffer = [0u32;
            (size_of::<ACL>() + size_of::<ACCESS_ALLOWED_ACE>() + SECURITY_MAX_SID_SIZE as usize)
                .div_ceil(size_of::<u32>())];
        let dacl = buffer.as_mut_ptr().cast::<ACL>();
        let mut descriptor = SECURITY_DESCRIPTOR::default();
        let ptr = addr_of_mut!(descriptor).cast();
        // SAFETY: buffer is DWORD aligned and sized for one maximum-size ACE.
        // Descriptor, DACL and owner SID are borrowed by the creation call only.
        unsafe {
            if InitializeAcl(dacl, size_of_val(&buffer) as u32, ACL_REVISION) == 0
                || AddAccessAllowedAceEx(dacl, ACL_REVISION, flags, FILE_ALL_ACCESS, sid) == 0
                || InitializeSecurityDescriptor(ptr, SECURITY_DESCRIPTOR_REVISION) == 0
                || SetSecurityDescriptorOwner(ptr, sid, 0) == 0
                || SetSecurityDescriptorDacl(ptr, 1, dacl, 0) == 0
                || SetSecurityDescriptorControl(ptr, SE_DACL_PROTECTED, SE_DACL_PROTECTED) == 0
            {
                return Err(CryptoError::Locked);
            }
        }
        operation(&SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: ptr,
            bInheritHandle: 0,
        })
    })
}

pub(super) fn check(file: &File, directory: bool) -> Result<()> {
    check_security(file, Some(directory))
}

// The installed command inherits the bin directory's ACL. It is not a key.
pub(crate) fn check_file_owner(file: &File) -> Result<()> {
    check_security(file, None)
}

fn check_security(file: &File, private: Option<bool>) -> Result<()> {
    current_user(|sid| {
        let mut descriptor = null_mut();
        let mut owner = null_mut();
        let mut dacl = null_mut();
        // SAFETY: the borrowed handle and writable outputs remain valid. On
        // success owner and DACL live in descriptor, released once by LocalFree.
        let status = unsafe {
            GetSecurityInfo(
                file.as_raw_handle(),
                SE_FILE_OBJECT,
                OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
                &mut owner,
                null_mut(),
                &mut dacl,
                null_mut(),
                &mut descriptor,
            )
        };
        if status != ERROR_SUCCESS {
            return Err(CryptoError::Locked);
        }
        let Some(directory) = private else {
            // SAFETY: owner and descriptor were returned by GetSecurityInfo.
            let owned = unsafe {
                let owned = !owner.is_null() && EqualSid(owner, sid) != 0;
                LocalFree(descriptor);
                owned
            };
            return if owned {
                Ok(())
            } else {
                Err(CryptoError::Locked)
            };
        };
        let mut ace = null_mut();
        let mut control = 0;
        let mut revision = 0;
        // SAFETY: GetAce returns a pointer into the OS-validated ACL. The ACE
        // header is inspected before the type-specific fields and embedded SID.
        let private = unsafe {
            let entry = !owner.is_null()
                && EqualSid(owner, sid) != 0
                && !dacl.is_null()
                && (*dacl).AceCount == 1
                && GetAce(dacl, 0, &mut ace) != 0;
            let ace = ace.cast::<ACCESS_ALLOWED_ACE>();
            let valid = entry
                && u32::from((*ace).Header.AceType) == ACCESS_ALLOWED_ACE_TYPE
                && EqualSid(addr_of_mut!((*ace).SidStart).cast(), sid) != 0
                && (!directory
                    || (u32::from((*ace).Header.AceFlags) & INHERIT == INHERIT
                        && GetSecurityDescriptorControl(descriptor, &mut control, &mut revision)
                            != 0
                        && control & SE_DACL_PROTECTED != 0));
            LocalFree(descriptor);
            valid
        };
        if private {
            Ok(())
        } else {
            Err(CryptoError::Locked)
        }
    })
}
