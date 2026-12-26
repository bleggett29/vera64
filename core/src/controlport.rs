//! What is plugged into the two control ports besides a joystick: a 1351
//! mouse or a pair of paddles, read through the SID's POT X/Y as VICE does
//! (joyport.c, mouse_1351.c, mouse_paddle.c, sid.c). CIA 1 port A bits 6/7
//! pick the port the SID sees; with both on, the two pots sit in parallel.
//
// Copyright (C) 2026 VERA Labs by Brian Scott.
// Derived from VICE, (C) the VICE Team.
// Licensed under the GNU General Public License v3 or later.

/// The SID samples the pots every 512 cycles.
pub const POT_PERIOD: u64 = 512;
/// Most counts a mouse axis moves per frame. The 1351's value wraps at 128, so
/// a driver that looks once a frame takes 64 counts or more for a move the
/// other way. (Drivers halve the value: two counts are one C64 pixel.)
const MOUSE_STEP: i32 = 62;

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Device {
    #[default]
    None,
    Mouse1351,
    Paddles,
}

impl Device {
    pub fn parse(s: &str) -> Option<Device> {
        match s.to_ascii_lowercase().as_str() {
            "none" | "joystick" | "off" => Some(Device::None),
            "mouse" | "1351" | "mouse1351" => Some(Device::Mouse1351),
            "paddles" | "paddle" => Some(Device::Paddles),
            _ => None,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Device::None => "none",
            Device::Mouse1351 => "mouse",
            Device::Paddles => "paddles",
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug)]
pub struct Port {
    pub device: Device,
    /// 1351: the position counters (x to the right, y up).
    pub mouse: (i32, i32),
    /// 1351: movement not yet fed to the counters.
    pub pending: (i32, i32),
    /// Paddles: what POT X and POT Y read (0-255).
    pub paddle: (u8, u8),
    /// Buttons: 1351 left/right, or the X and Y paddles' buttons.
    pub buttons: (bool, bool),
}

impl Default for Port {
    fn default() -> Port {
        Port { device: Device::None, mouse: (0, 0), pending: (0, 0), paddle: (0xff, 0xff), buttons: (false, false) }
    }
}

impl Port {
    /// The joystick lines the buttons pull low (bit set = pulled low).
    pub fn lines(&self) -> u8 {
        let (a, b) = self.buttons;
        match self.device {
            Device::None => 0,
            // left = fire, right = up
            Device::Mouse1351 => (a as u8) << 4 | b as u8,
            // X paddle = left, Y paddle = right
            Device::Paddles => (a as u8) << 2 | (b as u8) << 3,
        }
    }

    fn pots(&self) -> (u8, u8) {
        match self.device {
            Device::None => (0xff, 0xff),
            Device::Mouse1351 => ((self.mouse.0 & 0x7f) as u8 + 0x40, (self.mouse.1 & 0x7f) as u8 + 0x40),
            Device::Paddles => self.paddle,
        }
    }

    fn feed(&mut self) {
        let step = |pos: &mut i32, pend: &mut i32| {
            let d = (*pend).clamp(-MOUSE_STEP, MOUSE_STEP);
            *pos += d;
            *pend -= d;
        };
        step(&mut self.mouse.0, &mut self.pending.0);
        step(&mut self.mouse.1, &mut self.pending.1);
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct ControlPorts {
    pub port: [Port; 2],
    sampled: u64,
    fed: u64,
    pot: (u8, u8),
}

impl Default for ControlPorts {
    fn default() -> ControlPorts {
        ControlPorts { port: [Port::default(); 2], sampled: 0, fed: 0, pot: (0xff, 0xff) }
    }
}

/// VICE calc_parallel_paddle_value: both ports selected.
fn parallel(a: u8, b: u8) -> u8 {
    match (a, b) {
        (0, _) | (_, 0) => 0,
        (255, x) | (x, 255) => x,
        _ => {
            let scale = 470000.0f64 / 255.0;
            let (r1, r2) = (scale * a as f64, scale * b as f64);
            (((r1 * r2) / (r1 + r2)) / scale) as u8
        }
    }
}

impl ControlPorts {
    /// Something here drives the pot lines.
    pub fn active(&self) -> bool {
        self.port.iter().any(|p| p.device != Device::None)
    }

    pub fn reset(&mut self) {
        self.sampled = 0;
        self.fed = 0;
        self.pot = (0xff, 0xff);
    }

    /// Move the 1351 in port `p`: dx to the right, dy down, in counts.
    pub fn move_mouse(&mut self, p: usize, dx: i32, dy: i32) {
        let q = &mut self.port[p].pending;
        q.0 = q.0.saturating_add(dx).clamp(-100_000, 100_000);
        q.1 = q.1.saturating_sub(dy).clamp(-100_000, 100_000);
    }

    /// POT X and Y as the SID holds them at `clk`; `mask` is CIA 1 PA6/7.
    pub fn read(&mut self, clk: u64, mask: u8, frame: u64) -> (u8, u8) {
        if (clk ^ self.sampled) & !(POT_PERIOD - 1) != 0 {
            self.sampled = clk & !(POT_PERIOD - 1);
            // movement goes in once a frame, however often the program looks
            if clk < self.fed || clk - self.fed >= frame - POT_PERIOD {
                self.fed = clk;
                for p in self.port.iter_mut() {
                    p.feed();
                }
            }
            let (a, b) = (self.port[0].pots(), self.port[1].pots());
            self.pot = match mask & 3 {
                1 => a,
                2 => b,
                3 => (parallel(a.0, b.0), parallel(a.1, b.1)),
                _ => (0xff, 0xff),
            };
        }
        self.pot
    }

    /// The last sampled values, without side effects.
    pub fn peek(&self) -> (u8, u8) {
        self.pot
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mouse_counts() {
        let mut c = ControlPorts::default();
        c.port[0].device = Device::Mouse1351;
        assert_eq!(c.read(1000, 1, 19656), (0x40, 0x40));
        c.move_mouse(0, 80, 10);
        // one frame later: at most 62 counts at once, y counts up
        assert_eq!(c.read(30_000, 1, 19656), (0x40 + 62, 0x40 + 0x76));
        assert_eq!(c.read(60_000, 1, 19656), (0x40 + 80, 0x40 + 0x76));
        // the other port selected: nothing there
        assert_eq!(c.read(90_000, 2, 19656), (0xff, 0xff));
    }
    #[test]
    fn paddles_parallel() {
        assert_eq!(parallel(100, 100), 50);
        assert_eq!(parallel(255, 7), 7);
        assert_eq!(parallel(0, 7), 0);
    }
}
