//! Basic start: mouse, keyboard and clipboard sharing.
//!
//! Clears session Transfer mode, stale F1/capture/handoff markers, stops
//! window handoff, then enables and restarts the mouse service.

use std::fs;

use crate::config::Config;

fn reset_session_state() {
    crate::extras::clear();
    let _ = fs::write(crate::runtime_state_path(crate::extras::F1_HELD_FILE), "0");
    let _ = fs::remove_file(crate::runtime_state_path(crate::extras::F1_DOWN_FILE));
    let _ = fs::remove_file(crate::runtime_state_path(crate::extras::F1_FIRED_FILE));
    let _ = fs::write(crate::runtime_state_path("lan-mouse-captured"), "0");
    let _ = fs::remove_file(crate::runtime_state_path("lan-mouse-drop"));
    let _ = fs::remove_file(crate::runtime_state_path("lan-mouse-left"));
}

pub fn run(config: &Config) -> Result<(), String> {
    reset_session_state();
    // The only ordinary way input sharing turns on: Alexandra runs `start`
    // (or clicks Start Lan Mouse).
    crate::input::write_switch(config, true)?;
    #[cfg(target_os = "linux")]
    crate::handoff::linux::start_basic(config)?;
    #[cfg(windows)]
    crate::handoff::windows::start_basic(config)?;
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = config;
        return Err("start is supported on Linux and Windows".into());
    }
    #[allow(unreachable_code)]
    {
        println!("Lan Mouse started: input sharing ON, clipboard sharing on.");
        println!("Transfer mode (files, messages, phone, handoff) and window handoff are off.");
        println!("Check with: lan-mouse status");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_clears_session_flags() {
        let dir = std::env::temp_dir().join(format!(
            "lan-mouse-start-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        // SAFETY: test process only; other tests use temp dirs too.
        unsafe { std::env::set_var("XDG_RUNTIME_DIR", &dir) };
        fs::write(dir.join("lan-mouse-extras"), "1").unwrap();
        fs::write(dir.join("lan-mouse-captured"), "1").unwrap();
        fs::write(dir.join("lan-mouse-drop"), "left").unwrap();
        fs::write(dir.join("lan-mouse-left"), "1").unwrap();
        fs::write(dir.join(crate::extras::F1_HELD_FILE), "1").unwrap();
        fs::write(dir.join(crate::extras::F1_DOWN_FILE), "x").unwrap();
        fs::write(dir.join(crate::extras::F1_FIRED_FILE), "x").unwrap();
        reset_session_state();
        assert_eq!(
            fs::read_to_string(dir.join("lan-mouse-extras")).unwrap(),
            "0"
        );
        assert_eq!(
            fs::read_to_string(dir.join("lan-mouse-captured")).unwrap(),
            "0"
        );
        assert_eq!(
            fs::read_to_string(dir.join(crate::extras::F1_HELD_FILE)).unwrap(),
            "0"
        );
        assert!(!dir.join("lan-mouse-drop").exists());
        assert!(!dir.join("lan-mouse-left").exists());
        assert!(!dir.join(crate::extras::F1_DOWN_FILE).exists());
        assert!(!dir.join(crate::extras::F1_FIRED_FILE).exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
