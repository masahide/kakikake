//! パイプ名を本人確認に使わない。所有者と許可先にはプロセスの TokenUser を使う。
use super::{Name, checked, owned};
use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::{GENERIC_ALL, HANDLE},
    Security::*,
    Storage::FileSystem::{
        FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, PIPE_ACCESS_DUPLEX,
    },
    System::{
        Pipes::{
            CreateNamedPipeW, GetNamedPipeServerProcessId, PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_TYPE_BYTE, PIPE_WAIT,
        },
        Threading::{
            GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
        },
    },
};

// SID は DWORD 境界に置く。TOKEN_USER 内の一時ポインタを持ち出さない。
pub(super) struct User([u32; SECURITY_MAX_SID_SIZE as usize / 4]);

impl User {
    pub(super) fn current() -> io::Result<Self> {
        // SAFETY: 自プロセスの擬似ハンドル。解放は不要。
        Self::process(unsafe { GetCurrentProcess() })
    }

    fn process(process: HANDLE) -> io::Result<Self> {
        let mut token = null_mut();
        let mut data = [0usize; 32];
        let mut len = 0;
        let mut user = User([0; SECURITY_MAX_SID_SIZE as usize / 4]);
        // SAFETY: 呼び出し中 process が有効。data は TOKEN_USER と最大長の SID を
        // 保持でき、取得に成功した場合だけ構造体を参照し、領域を離れる前にコピーする。
        unsafe {
            checked(OpenProcessToken(process, TOKEN_QUERY, &mut token))?;
            let token = OwnedHandle::from_raw_handle(token);
            checked(GetTokenInformation(
                token.as_raw_handle(),
                TokenUser,
                data.as_mut_ptr().cast(),
                size_of_val(&data) as u32,
                &mut len,
            ))?;
            let info = &*data.as_ptr().cast::<TOKEN_USER>();
            checked(CopySid(
                SECURITY_MAX_SID_SIZE,
                user.0.as_mut_ptr().cast(),
                info.User.Sid,
            ))?;
        }
        Ok(user)
    }

    fn sid(&self) -> PSID {
        self.0.as_ptr().cast_mut().cast()
    }

    pub(super) fn create(&self, path: &Name) -> io::Result<OwnedHandle> {
        let mut acl = [0u32; 32];
        let mut descriptor = SECURITY_DESCRIPTOR::default();
        let sd = (&raw mut descriptor).cast();
        let acl_ptr = acl.as_mut_ptr().cast();
        // SAFETY: sd、ACL、本人の SID は CreateNamedPipeW が戻るまで保持する。
        // DACL は空から開始し本人向けの許可を1件だけ追加する。ハンドルは継承させない。
        unsafe {
            checked(InitializeSecurityDescriptor(sd, 1))?;
            checked(SetSecurityDescriptorOwner(sd, self.sid(), 0))?;
            checked(InitializeAcl(
                acl_ptr,
                size_of_val(&acl) as u32,
                ACL_REVISION,
            ))?;
            checked(AddAccessAllowedAce(
                acl_ptr,
                ACL_REVISION,
                GENERIC_ALL,
                self.sid(),
            ))?;
            checked(SetSecurityDescriptorDacl(sd, 1, acl_ptr, 0))?;
            let attributes = SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: sd,
                bInheritHandle: 0,
            };
            owned(CreateNamedPipeW(
                path.0.as_ptr(),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                65536,
                65536,
                0,
                &attributes,
            ))
        }
    }

    pub(super) fn verify_server(&self, pipe: &OwnedHandle) -> io::Result<OwnedHandle> {
        let mut data = [0usize; 64];
        let sd = data.as_mut_ptr().cast();
        let mut owner = null_mut();
        let mut len = 0;
        let mut defaulted = 0;
        let mut pid = 0;
        let denied = io::ErrorKind::PermissionDenied;
        // SAFETY: 接続したハンドルを保持し、そのセキュリティ記述子の所有者を
        // data が生存している間だけ参照する。プロセスハンドルも比較中保持する。
        unsafe {
            checked(GetKernelObjectSecurity(
                pipe.as_raw_handle(),
                OWNER_SECURITY_INFORMATION,
                sd,
                size_of_val(&data) as u32,
                &mut len,
            ))?;
            checked(GetSecurityDescriptorOwner(sd, &mut owner, &mut defaulted))?;
            if owner.is_null() || EqualSid(self.sid(), owner) == 0 {
                return Err(denied.into());
            }
            checked(GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut pid))?;
            let process = owned(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid))?;
            let user = Self::process(process.as_raw_handle())?;
            if EqualSid(self.sid(), user.sid()) == 0 {
                return Err(denied.into());
            }
            Ok(process)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{IO_LIMIT, exchange, listen, tests::name};
    use super::*;

    #[test]
    fn only_the_owner_has_an_allow_entry() {
        let user = User::current().unwrap();
        let pipe = user.create(&Name::new(&name()).unwrap()).unwrap();
        let mut data = [0usize; 128];
        let sd = data.as_mut_ptr().cast();
        let (mut len, mut present, mut defaulted) = (0, 0, 0);
        let (mut owner, mut acl, mut ace) = (null_mut(), null_mut(), null_mut());
        // SAFETY: data の生存中に OS から取得した所有者と DACL を調べる。
        unsafe {
            checked(GetKernelObjectSecurity(
                pipe.as_raw_handle(),
                OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
                sd,
                size_of_val(&data) as u32,
                &mut len,
            ))
            .unwrap();
            checked(GetSecurityDescriptorOwner(sd, &mut owner, &mut defaulted)).unwrap();
            assert!(!owner.is_null() && EqualSid(owner, user.sid()) != 0);
            checked(GetSecurityDescriptorDacl(
                sd,
                &mut present,
                &mut acl,
                &mut defaulted,
            ))
            .unwrap();
            assert!(present != 0 && !acl.is_null());
            assert_eq!((*acl).AceCount, 1);
            checked(GetAce(acl, 0, &mut ace)).unwrap();
            let entry = ace.cast::<ACCESS_ALLOWED_ACE>();
            assert_eq!((*entry).Header.AceType, 0);
            let sid = (&raw mut (*entry).SidStart).cast();
            assert_ne!(EqualSid(sid, user.sid()), 0);
        }
    }

    #[test]
    fn a_mismatched_expected_owner_never_dispatches_a_request() {
        let mut other = User([0; SECURITY_MAX_SID_SIZE as usize / 4]);
        let mut size = SECURITY_MAX_SID_SIZE;
        // SAFETY: テスト用に実際の本人とは異なる既知 SID を作る。ACL には使わない。
        unsafe {
            checked(CreateWellKnownSid(
                WinWorldSid,
                null_mut(),
                other.0.as_mut_ptr().cast(),
                &mut size,
            ))
            .unwrap();
        }
        let id = name();
        let (tx, rx) = std::sync::mpsc::channel();
        let server = listen(&id, move |b| {
            tx.send(()).unwrap();
            b
        })
        .unwrap();
        let rejected = exchange(&Name::new(&id).unwrap(), &other, &[1], IO_LIMIT, IO_LIMIT);
        assert_eq!(
            rejected.err().unwrap().kind(),
            io::ErrorKind::PermissionDenied
        );
        assert!(super::super::call(&id, &[]).is_ok());
        drop(server);
        assert_eq!(rx.iter().count(), 1);
    }
}
