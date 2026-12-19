pub const DEFAULT: &str = "Ctrl+Alt+Shift+I";

#[cfg(any(windows, test))]
pub fn parse(input: &str) -> Result<(u32, u32), String> {
    let parts: Vec<_> = input
        .split('+')
        .map(|s| s.trim().to_ascii_uppercase())
        .collect();
    let Some((key, modifiers)) = parts.split_last() else {
        return Err(usage());
    };
    let mut flags = 0;
    for part in modifiers {
        let flag = match part.as_str() {
            "ALT" => 1,
            "CTRL" | "CONTROL" => 2,
            "SHIFT" => 4,
            _ => return Err(usage()),
        };
        if flags & flag != 0 {
            return Err(usage());
        }
        flags |= flag;
    }
    if flags & 3 == 0 || key.len() != 1 || !key.as_bytes()[0].is_ascii_alphanumeric() {
        return Err(usage());
    }
    Ok((flags, u32::from(key.as_bytes()[0])))
}
#[cfg(any(windows, test))]
fn usage() -> String {
    format!("Ctrl 또는 Alt와 영문자·숫자를 입력하세요. 예시 {DEFAULT}")
}

#[cfg(windows)]
mod platform {
    use std::{
        ffi::c_void,
        sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
        time::Duration,
    };

    #[repr(C)]
    struct Message {
        hwnd: *mut c_void,
        message: u32,
        wparam: usize,
        lparam: isize,
        time: u32,
        x: i32,
        y: i32,
        private: u32,
    }
    #[link(name = "user32")]
    extern "system" {
        fn RegisterHotKey(hwnd: *mut c_void, id: i32, modifiers: u32, key: u32) -> i32;
        fn UnregisterHotKey(hwnd: *mut c_void, id: i32) -> i32;
        fn PeekMessageW(
            message: *mut Message,
            hwnd: *mut c_void,
            min: u32,
            max: u32,
            remove: u32,
        ) -> i32;
    }

    pub enum Event {
        Pressed,
        Registered(String),
        Error(String),
    }

    #[derive(Default)]
    pub struct Hook {
        input: Option<Sender<(String, u32, u32)>>,
        output: Option<Receiver<Event>>,
    }
    impl Hook {
        pub fn register(&mut self, input: &str) -> Result<(), String> {
            let (flags, key) = super::parse(input)?;
            if self.input.is_none() {
                let (send, recv) = mpsc::channel();
                let (events, receive) = mpsc::channel();
                std::thread::Builder::new()
                    .name("atlas-inbox-shortcut".into())
                    .spawn(move || listen(recv, events))
                    .map_err(|e| e.to_string())?;
                self.input = Some(send);
                self.output = Some(receive);
            }
            self.input
                .as_ref()
                .unwrap()
                .send((input.into(), flags, key))
                .map_err(|e| e.to_string())
        }
        pub fn poll(&self) -> Option<Event> {
            self.output.as_ref()?.try_recv().ok()
        }
    }
    fn listen(input: Receiver<(String, u32, u32)>, output: Sender<Event>) {
        const WM_HOTKEY: u32 = 0x0312;
        const PM_REMOVE: u32 = 1;
        const MOD_NOREPEAT: u32 = 0x4000;
        let hwnd = std::ptr::null_mut();
        let mut active = 0;
        loop {
            let mut message = std::mem::MaybeUninit::<Message>::uninit();
            // A null HWND registers against this thread's Win32 message queue.
            while unsafe {
                PeekMessageW(message.as_mut_ptr(), hwnd, WM_HOTKEY, WM_HOTKEY, PM_REMOVE)
            } != 0
            {
                let message = unsafe { message.assume_init_ref() };
                if active != 0 && message.wparam == active as usize {
                    let _ = output.send(Event::Pressed);
                }
            }
            match input.recv_timeout(Duration::from_millis(50)) {
                Ok((text, flags, key)) => {
                    let candidate = if active == 1 { 2 } else { 1 };
                    if unsafe { RegisterHotKey(hwnd, candidate, flags | MOD_NOREPEAT, key) } == 0 {
                        let _ = output.send(Event::Error("This shortcut is reserved or already in use. / 단축키가 이미 사용 중입니다.".into()));
                        continue;
                    }
                    if active != 0 {
                        unsafe { UnregisterHotKey(hwnd, active) };
                    }
                    active = candidate;
                    let _ = output.send(Event::Registered(text));
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        if active != 0 {
            unsafe { UnregisterHotKey(hwnd, active) };
        }
    }
}
#[cfg(windows)]
pub use platform::{Event, Hook};

#[cfg(test)]
mod tests {
    #[test]
    fn hotkey_has_valid_win32_modifiers() {
        assert_eq!(super::parse(super::DEFAULT), Ok((7, u32::from(b'I'))));
        assert!(super::parse("Ctrl+Alt+F12").is_err());
        assert!(super::parse("Ctrl+Ctrl+X").is_err());
        assert!(super::parse("Win+X").is_err());
    }
}
