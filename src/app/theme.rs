//! Theme and color palette management for cross-terminal compatibility.
//!
//! Provides semantic color tokens that adapt to light/dark terminal themes.

use ratatui::style::Color;
use std::env;
use std::io::{Read, Write};
use std::str::FromStr;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeMode {
    Dark,
    Light,
    #[default]
    Auto,
}

impl FromStr for ThemeMode {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "dark" => Ok(ThemeMode::Dark),
            "light" => Ok(ThemeMode::Light),
            "auto" => Ok(ThemeMode::Auto),
            _ => Err(()),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub primary: Color,
    pub secondary: Color,
    pub muted: Color,
    pub accent: Color,
    pub accent_alt: Color,
    pub success: Color,
    pub warning: Color,
    pub error: Color,
    pub info: Color,
    pub border: Color,
    pub highlight: Color,
    pub logo: Color,
}

impl Palette {
    pub fn dark() -> Self {
        Self {
            primary: Color::White,
            secondary: Color::Gray,
            muted: Color::Gray,
            accent: Color::Cyan,
            accent_alt: Color::Yellow,
            success: Color::Green,
            warning: Color::Yellow,
            error: Color::Red,
            info: Color::Blue,
            border: Color::Gray,
            highlight: Color::Yellow,
            logo: Color::Cyan,
        }
    }

    pub fn light() -> Self {
        Self {
            primary: Color::Black,
            secondary: Color::Rgb(80, 80, 80),
            muted: Color::Rgb(100, 100, 100),
            accent: Color::Rgb(0, 120, 120),
            accent_alt: Color::Rgb(160, 120, 0),
            success: Color::Rgb(0, 100, 0),
            warning: Color::Rgb(160, 120, 0),
            error: Color::Rgb(160, 0, 0),
            info: Color::Rgb(0, 0, 160),
            border: Color::Rgb(100, 100, 100),
            highlight: Color::Rgb(160, 120, 0),
            logo: Color::Rgb(0, 120, 120),
        }
    }

    pub fn from_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self::dark(),
            ThemeMode::Light => Self::light(),
            ThemeMode::Auto => {
                if detect_light_theme() {
                    Self::light()
                } else {
                    Self::dark()
                }
            }
        }
    }

    pub fn refresh(&mut self, mode: ThemeMode) {
        *self = Self::from_mode(mode);
    }
}

impl Default for Palette {
    fn default() -> Self {
        Self::dark()
    }
}

fn detect_light_theme() -> bool {
    if let Ok(val) = env::var("POWERFIXER_THEME") {
        return val.to_lowercase() == "light";
    }

    if let Some(is_light) = query_terminal_background() {
        return is_light;
    }

    if let Ok(val) = env::var("COLORFGBG") {
        let parts: Vec<&str> = val.split(';').collect();
        if parts.len() >= 2 {
            if let Ok(bg) = parts.last().unwrap_or(&"0").parse::<u8>() {
                return bg >= 7;
            }
        }
    }

    if let Ok(val) = env::var("TERM_BACKGROUND") {
        return val.to_lowercase() == "light";
    }

    if let Ok(val) = env::var("ITERM_PROFILE") {
        let lower = val.to_lowercase();
        if lower.contains("light") {
            return true;
        }
    }

    if let Ok(val) = env::var("TERMINAL_THEME") {
        return val.to_lowercase() == "light";
    }

    false
}

fn query_terminal_background() -> Option<bool> {
    use std::fs::OpenOptions;
    use std::os::unix::io::AsRawFd;

    let tty = OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/tty")
        .ok()?;

    let fd = tty.as_raw_fd();
    let mut old_termios: libc::termios = unsafe { std::mem::zeroed() };
    if unsafe { libc::tcgetattr(fd, &mut old_termios) } != 0 {
        return None;
    }

    let mut new_termios = old_termios;
    new_termios.c_lflag &= !(libc::ICANON | libc::ECHO);
    new_termios.c_cc[libc::VMIN] = 0;
    new_termios.c_cc[libc::VTIME] = 1;
    if unsafe { libc::tcsetattr(fd, libc::TCSANOW, &new_termios) } != 0 {
        return None;
    }

    let mut tty_write = tty.try_clone().ok()?;
    let mut tty_read = tty;

    let _ = tty_write.write_all(b"\x1b]11;?\x1b\\");
    let _ = tty_write.flush();

    std::thread::sleep(Duration::from_millis(100));

    let mut response = vec![0u8; 64];
    let n = tty_read.read(&mut response).unwrap_or(0);

    unsafe { libc::tcsetattr(fd, libc::TCSANOW, &old_termios) };

    if n == 0 {
        return None;
    }

    let response_str = String::from_utf8_lossy(&response[..n]);
    parse_osc11_response(&response_str)
}

fn parse_osc11_response(response: &str) -> Option<bool> {
    let rgb_start = response.find("rgb:")?;
    let color_part = &response[rgb_start + 4..];
    let end = color_part.find(['\x1b', '\x07'])?;
    let color_str = &color_part[..end];

    let parts: Vec<&str> = color_str.split('/').collect();
    if parts.len() != 3 {
        return None;
    }

    let r = u16::from_str_radix(parts[0], 16).ok()?;
    let g = u16::from_str_radix(parts[1], 16).ok()?;
    let b = u16::from_str_radix(parts[2], 16).ok()?;

    let max_val = if parts[0].len() == 4 { 0xFFFF } else { 0xFF };
    let r_norm = r as f32 / max_val as f32;
    let g_norm = g as f32 / max_val as f32;
    let b_norm = b as f32 / max_val as f32;

    let luminance = 0.299 * r_norm + 0.587 * g_norm + 0.114 * b_norm;

    Some(luminance > 0.5)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_theme_mode_from_str() {
        assert_eq!("dark".parse::<ThemeMode>(), Ok(ThemeMode::Dark));
        assert_eq!("DARK".parse::<ThemeMode>(), Ok(ThemeMode::Dark));
        assert_eq!("light".parse::<ThemeMode>(), Ok(ThemeMode::Light));
        assert_eq!("Light".parse::<ThemeMode>(), Ok(ThemeMode::Light));
        assert_eq!("auto".parse::<ThemeMode>(), Ok(ThemeMode::Auto));
        assert!("invalid".parse::<ThemeMode>().is_err());
    }

    #[test]
    fn test_palette_dark_uses_gray() {
        let palette = Palette::dark();
        assert_eq!(palette.secondary, Color::Gray);
        assert_eq!(palette.muted, Color::Gray);
    }

    #[test]
    fn test_palette_light_uses_rgb_colors() {
        let palette = Palette::light();
        assert_eq!(palette.secondary, Color::Rgb(80, 80, 80));
        assert_eq!(palette.muted, Color::Rgb(100, 100, 100));
    }
}
