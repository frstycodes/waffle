// Windows' speller (ISpellChecker), which answers in UTF-16 units. The app's main thread has COM set up already.
use std::{cell::RefCell, mem::ManuallyDrop, ops::Range};

use windows::{
    Win32::{
        Globalization::{GetLocaleInfoEx, GetUserDefaultLocaleName, ISpellChecker, ISpellCheckerFactory, LOCALE_SLOCALIZEDDISPLAYNAME, SpellCheckerFactory},
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, IEnumString},
    },
    core::{HSTRING, PWSTR},
};

// The longest locale name Windows has (LOCALE_NAME_MAX_LENGTH), and room for a language's name.
const LOCALE_NAME: usize = 85;
const DISPLAY_NAME: usize = 256;

thread_local! {
    // Never released as the thread ends: by then Windows has killed the app's other threads, and COM waits for them
    // forever, leaving a process that can't be killed and still holds the app's single-instance lock.
    static CHECKER: RefCell<ManuallyDrop<Option<ISpellChecker>>> = const { RefCell::new(ManuallyDrop::new(None)) };
}

fn factory() -> Option<ISpellCheckerFactory> {
    // SAFETY: an in-process COM object, made and used on the main thread.
    unsafe { CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER) }.ok()
}

fn strings(all: &IEnumString, limit: usize) -> Vec<String> {
    let mut out = Vec::new();
    while out.len() < limit {
        let mut next = [PWSTR::null()];
        // SAFETY: Next fills the one slot with a string that is ours to free.
        unsafe {
            if all.Next(&mut next, None).is_err() || next[0].is_null() {
                break;
            }
            out.extend(next[0].to_string());
            CoTaskMemFree(Some(next[0].0 as *const _));
        }
    }
    out
}

fn local_language() -> Option<String> {
    let mut name = [0u16; LOCALE_NAME];
    // SAFETY: writes at most the buffer it is given, its end included in the count.
    let len = unsafe { GetUserDefaultLocaleName(&mut name) };
    (len > 1).then(|| String::from_utf16_lossy(&name[..len as usize - 1]))
}

pub(super) fn use_language(language: Option<&str>) {
    let language = language.map(str::to_owned).or_else(local_language).unwrap_or_else(|| "en-US".to_owned());
    let tag = HSTRING::from(language);
    // SAFETY: plain calls on a live object.
    let made = factory().and_then(|factory| unsafe { factory.CreateSpellChecker(&tag) }.ok());
    CHECKER.with(|checker| **checker.borrow_mut() = made);
}

fn with<T>(ask: impl FnOnce(&ISpellChecker) -> Option<T>) -> Option<T> {
    CHECKER.with(|checker| checker.borrow().as_ref().and_then(ask))
}

pub(super) fn misspelled(text: &str) -> Vec<Range<usize>> {
    with(|checker| {
        // SAFETY: plain calls on live objects; Next leaves None at the end.
        unsafe {
            let errors = checker.Check(&HSTRING::from(text)).ok()?;
            let mut found = Vec::new();
            loop {
                let mut error = None;
                if errors.Next(&mut error).is_err() {
                    break;
                }
                let Some(error) = error else { break };
                if let (Ok(start), Ok(len)) = (error.StartIndex(), error.Length()) {
                    found.push(start as usize..(start + len) as usize);
                }
            }
            Some(found)
        }
    })
    .unwrap_or_default()
}

pub(super) fn suggestions(word: &str, limit: usize) -> Vec<String> {
    // SAFETY: a plain call on a live object.
    with(|checker| unsafe { checker.Suggest(&HSTRING::from(word)) }.ok()).map(|all| strings(&all, limit)).unwrap_or_default()
}

pub(super) fn learn(word: &str) {
    // SAFETY: a plain call on a live object.
    with(|checker| unsafe { checker.Add(&HSTRING::from(word)) }.ok());
}

pub(super) fn languages() -> Vec<(String, String)> {
    // SAFETY: a plain call on a live object.
    let codes = factory().and_then(|factory| unsafe { factory.SupportedLanguages() }.ok()).map(|all| strings(&all, usize::MAX)).unwrap_or_default();
    codes.into_iter().map(|code| (code.clone(), display_name(&code).unwrap_or(code))).collect()
}

fn display_name(code: &str) -> Option<String> {
    let mut name = [0u16; DISPLAY_NAME];
    // SAFETY: writes at most the buffer it is given, its end included in the count.
    let len = unsafe { GetLocaleInfoEx(&HSTRING::from(code), LOCALE_SLOCALIZEDDISPLAYNAME, Some(&mut name)) };
    (len > 1).then(|| String::from_utf16_lossy(&name[..len as usize - 1]))
}
