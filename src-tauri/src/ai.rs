//! The one part of Emend that goes online, and only after the user turns it on
//! and presses Send. Keys are kept on this PC and never handed to the window.

use emend_formats::renpy_repair::{parse_advice, Advice, INSTRUCTIONS};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;

struct Provider {
    name: &'static str,
    host: &'static str,
    path: &'static str,
    model: &'static str,
}

const GROQ: Provider = Provider { name: "Groq", host: "api.groq.com", path: "/openai/v1/chat/completions", model: "openai/gpt-oss-120b" };
const OPENROUTER: Provider = Provider { name: "OpenRouter", host: "openrouter.ai", path: "/api/v1/chat/completions", model: "openrouter/free" };

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Account {
    key: String,
    /// Blank uses the provider's default.
    model: String,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub enabled: bool,
    groq: Account,
    openrouter: Account,
}

#[derive(Serialize)]
pub struct AccountView {
    has_key: bool,
    model: String,
    default_model: &'static str,
}

#[derive(Serialize)]
pub struct SettingsView {
    enabled: bool,
    groq: AccountView,
    openrouter: AccountView,
}

impl Settings {
    pub fn load(path: &Path) -> Settings {
        std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        emend_safe::atomic_write(path, text.as_bytes()).map_err(|e| e.to_string())
    }

    pub fn view(&self) -> SettingsView {
        let view = |a: &Account, p: &Provider| AccountView { has_key: !a.key.is_empty(), model: a.model.clone(), default_model: p.model };
        SettingsView { enabled: self.enabled, groq: view(&self.groq, &GROQ), openrouter: view(&self.openrouter, &OPENROUTER) }
    }

    /// `key` of None keeps the stored one; an empty one removes it.
    pub fn set_account(&mut self, provider: &str, key: Option<String>, model: Option<String>) -> Result<(), String> {
        let account = match provider {
            "groq" => &mut self.groq,
            "openrouter" => &mut self.openrouter,
            _ => return Err("unknown provider".into()),
        };
        if let Some(key) = key {
            let key = key.trim();
            // The key goes into a header, so nothing that could start another one.
            if !key.chars().all(|c| c.is_ascii_graphic()) {
                return Err("that does not look like a key".into());
            }
            account.key = key.to_string();
        }
        if let Some(model) = model {
            account.model = model.trim().to_string();
        }
        Ok(())
    }

    /// Asks the providers that have a key, in order, until one gives an answer
    /// Emend can use.
    pub fn ask(&self, request: &str) -> Result<(&'static str, Advice), String> {
        if !self.enabled {
            return Err("Ask AI is turned off in Settings".into());
        }
        let mut problems = Vec::new();
        for (account, provider) in [(&self.groq, &GROQ), (&self.openrouter, &OPENROUTER)] {
            if account.key.is_empty() {
                continue;
            }
            match ask_one(provider, account, request) {
                Ok(advice) => return Ok((provider.name, advice)),
                Err(e) => problems.push(format!("{}: {e}", provider.name)),
            }
        }
        if problems.is_empty() {
            return Err("add a Groq or OpenRouter key in Settings first".into());
        }
        Err(problems.join(". "))
    }
}

fn ask_one(provider: &Provider, account: &Account, request: &str) -> Result<Advice, String> {
    let model = if account.model.is_empty() { provider.model } else { &account.model };
    let mut body = json!({
        "model": model,
        "messages": [{ "role": "system", "content": INSTRUCTIONS }, { "role": "user", "content": request }],
        "temperature": 0,
        "max_tokens": 3000,
    });
    if provider.name == GROQ.name && model.starts_with("openai/gpt-oss") {
        body["reasoning_effort"] = "low".into();
    }
    let (status, text) = http::post(provider.host, provider.path, &account.key, &body.to_string())?;
    let reply: Value = serde_json::from_str(&text).unwrap_or_default();
    match status {
        200 => {}
        401 | 403 => return Err("the key was not accepted".into()),
        429 => return Err("the free limit is used up for now, try again later".into()),
        _ => return Err(format!("{status} {}", reply["error"]["message"].as_str().unwrap_or("the request failed"))),
    }
    let content = reply["choices"][0]["message"]["content"].as_str().ok_or("the reply was empty")?;
    parse_advice(content).map_err(|e| e.to_string())
}

#[cfg(windows)]
mod http {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Networking::WinHttp::*;

    const MAX_REPLY: usize = 1024 * 1024;

    struct Handle(*mut core::ffi::c_void);

    impl Handle {
        fn new(raw: *mut core::ffi::c_void) -> Result<Handle, String> {
            if raw.is_null() {
                Err(failed())
            } else {
                Ok(Handle(raw))
            }
        }
    }

    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }

    fn failed() -> String {
        format!("could not connect ({})", std::io::Error::last_os_error())
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    fn check(ok: i32) -> Result<(), String> {
        if ok == 0 {
            Err(failed())
        } else {
            Ok(())
        }
    }

    /// An HTTPS POST of JSON with a bearer key. Returns the status and body.
    pub fn post(host: &str, path: &str, key: &str, body: &str) -> Result<(u32, String), String> {
        let headers = wide(&format!("Content-Type: application/json\r\nAuthorization: Bearer {key}\r\n"));
        // SAFETY: every pointer is to a buffer that outlives the call, with its
        // real length, and each handle is closed once by its Drop.
        unsafe {
            let session = Handle::new(WinHttpOpen(wide("Emend").as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0))?;
            check(WinHttpSetTimeouts(session.0, 15_000, 15_000, 30_000, 120_000))?;
            let connection = Handle::new(WinHttpConnect(session.0, wide(host).as_ptr(), INTERNET_DEFAULT_HTTPS_PORT, 0))?;
            let request = Handle::new(WinHttpOpenRequest(connection.0, wide("POST").as_ptr(), wide(path).as_ptr(), null(), null(), null(), WINHTTP_FLAG_SECURE))?;
            // A redirect would carry the key to another address.
            let never: u32 = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
            check(WinHttpSetOption(request.0, WINHTTP_OPTION_REDIRECT_POLICY, (&never as *const u32).cast(), 4))?;
            let length = u32::try_from(body.len()).map_err(|_| "the request is too large")?;
            check(WinHttpSendRequest(request.0, headers.as_ptr(), u32::MAX, body.as_ptr().cast(), length, length, 0))?;
            check(WinHttpReceiveResponse(request.0, null_mut()))?;

            let mut status: u32 = 0;
            let mut size: u32 = 4;
            check(WinHttpQueryHeaders(
                request.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                null(),
                (&mut status as *mut u32).cast(),
                &mut size,
                null_mut(),
            ))?;

            let mut reply = Vec::new();
            let mut chunk = [0u8; 8192];
            loop {
                let mut read = 0;
                check(WinHttpReadData(request.0, chunk.as_mut_ptr().cast(), chunk.len() as u32, &mut read))?;
                if read == 0 || reply.len() > MAX_REPLY {
                    break;
                }
                reply.extend_from_slice(&chunk[..read as usize]);
            }
            Ok((status, String::from_utf8_lossy(&reply).into_owned()))
        }
    }
}

#[cfg(not(windows))]
mod http {
    pub fn post(_: &str, _: &str, _: &str, _: &str) -> Result<(u32, String), String> {
        Err("Ask AI is only available on Windows".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_stored_but_never_shown() {
        let mut s = Settings::default();
        s.set_account("groq", Some(" abc123 ".into()), None).unwrap();
        assert!(!serde_json::to_string(&s.view()).unwrap().contains("abc123"));
        assert!(s.set_account("groq", Some("a\r\nHost: x".into()), None).is_err());
        s.set_account("groq", None, Some("m".into())).unwrap();
        assert_eq!(s.groq.key, "abc123");
        assert!(s.ask("x").is_err(), "off until turned on");
    }

    /// Sends a made-up key, so it checks the connection and the error path.
    #[test]
    #[ignore = "goes online"]
    fn a_bad_key_is_reported() {
        for (provider, key) in [(&GROQ, "gsk_not_a_key"), (&OPENROUTER, "sk-or-not-a-key")] {
            let account = Account { key: key.into(), model: String::new() };
            assert_eq!(ask_one(provider, &account, "hello").unwrap_err(), "the key was not accepted", "{}", provider.name);
        }
    }
}
