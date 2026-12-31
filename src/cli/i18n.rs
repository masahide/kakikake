//! 表示言語は CLI の呼び出しごとに決める。Vault や保存済みのログには書き込まない。
use clap::ValueEnum;
use std::{cell::Cell, env, ffi::OsString};

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub(super) enum Language {
    Ja,
    #[default]
    En,
}

thread_local! {
    static LANGUAGE: Cell<Language> = const { Cell::new(Language::En) };
}

pub(super) fn current() -> Language {
    LANGUAGE.get()
}

pub(super) fn text(ja: &'static str, en: &'static str) -> &'static str {
    match current() {
        Language::Ja => ja,
        Language::En => en,
    }
}

impl Language {
    // 同じ watch のスレッドが複数の要求を処理する。終了経路を問わず元の言語に戻す。
    pub(super) fn scope<T>(self, f: impl FnOnce() -> T) -> T {
        struct Restore(Language);
        impl Drop for Restore {
            fn drop(&mut self) {
                LANGUAGE.set(self.0);
            }
        }
        let _restore = Restore(LANGUAGE.replace(self));
        f()
    }

    pub(super) fn option<'a>(
        mut options: impl Iterator<Item = &'a OsString>,
    ) -> Result<Option<Self>, ()> {
        let mut selected = None;
        while let Some(arg) = options.next() {
            let value = if arg == "--lang" {
                options.next().and_then(|v| v.to_str()).ok_or(())?
            } else if arg.as_encoded_bytes().starts_with(b"--lang=") {
                arg.to_str()
                    .and_then(|s| s.strip_prefix("--lang="))
                    .ok_or(())?
            } else {
                continue;
            };
            if selected.is_some() {
                return Err(());
            }
            selected = Some(Self::from_str(value, false).map_err(|_| ())?);
        }
        Ok(selected)
    }

    fn locale(value: &str) -> Option<Self> {
        let code = value.trim().split(['_', '-', '.', '@']).next()?;
        Self::from_str(code, true).ok()
    }

    pub(super) fn detect() -> Self {
        if let Ok(value) = env::var("KAKIKAKE_LANG")
            && let Some(lang) = Self::locale(&value)
        {
            return lang;
        }
        for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
            if let Ok(value) = env::var(key)
                && !value.trim().is_empty()
            {
                return Self::locale(&value).unwrap_or_default();
            }
        }
        #[cfg(windows)]
        {
            use windows_sys::Win32::{
                Globalization::GetUserDefaultUILanguage, System::SystemServices::LANG_JAPANESE,
            };
            // SAFETY: 引数はなく、返された LANGID の下位10ビットが言語を表す。
            let id = unsafe { GetUserDefaultUILanguage() };
            if u32::from(id) & 0x3ff == LANG_JAPANESE {
                return Self::Ja;
            }
        }
        Self::default()
    }
}

// 各メッセージは両言語を必須にする。名前付き引数の不足・余分は format! が
// コンパイル時に検出する。原文やパスが入った出力を後から置換しない。
macro_rules! messages {
    ($($name:ident $(($($arg:ident),+))? { ja: $ja:literal, en: $en:literal, })*) => {
        $(messages!(@item $name $(($($arg),+))? $ja $en);)*
    };
    (@item $name:ident $ja:literal $en:literal) => {
        pub(in crate::cli) fn $name() -> &'static str {
            super::text($ja, $en)
        }
    };
    (@item $name:ident ($($arg:ident),+) $ja:literal $en:literal) => {
        pub(in crate::cli) fn $name($($arg: impl std::fmt::Display),+) -> String {
            match super::current() {
                super::Language::Ja => format!($ja, $($arg = $arg),+),
                super::Language::En => format!($en, $($arg = $arg),+),
            }
        }
    };
}

pub(super) mod common;
pub(super) mod errors;
pub(super) mod history;
pub(super) mod recovery;
pub(super) mod setup;
pub(super) mod status;
pub(super) mod sync;
pub(super) mod watch;
