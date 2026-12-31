//! ذاكرة Atari 2600 الأساسية

use crate::tia::Tia;
pub type TraceFn = fn(u16, u8, u16, u32);

pub const RAM_SIZE: usize = 128;
pub const ROM_SIZE: usize = 4096;

pub struct Memory {
    pub ram: [u8; RAM_SIZE],
    pub rom: [u8; ROM_SIZE],
    pub tia: Tia,
    pub riot_regs: [u8; 0x40],
    pub riot_timer: u8,
    pub riot_prescaler: u32,
    pub riot_prescaler_value: u32,
    pub riot_timer_started: bool,
    pub riot_underflow: bool,
    pub swcha: u8,
    pub swchb: u8,
    pub trace_tia: bool,
    pub trace_fn: Option<TraceFn>,
}

impl Memory {
    pub const fn new() -> Self {
        Self {
            ram: [0; RAM_SIZE],
            rom: [0; ROM_SIZE],
            tia: Tia::new(),
            riot_regs: [0; 0x40],
            riot_timer: 0,
            riot_prescaler: 1,
            riot_prescaler_value: 1,
            riot_timer_started: false,
            riot_underflow: false,
            swcha: 0xFF,
            swchb: 0x0F, // ✅ البت 3 = 1 → وضع الألوان
            trace_tia: false,
            trace_fn: None,
        }
    }

    pub fn load_rom(&mut self, data: &[u8]) {
        let len = data.len();
        if len == 4096 {
            // روم 4K (حجم كامل)
            self.rom.copy_from_slice(data);
        } else if len == 2048 {
            // روم 2K (يُعكس مرتين لملء 4K)
            self.rom[..2048].copy_from_slice(data);
            self.rom[2048..4096].copy_from_slice(data);
        } else if len == 1024 {
            // روم 1K (يُعكس 4 مرات لملء 4K)
            self.rom[..1024].copy_from_slice(data);
            self.rom[1024..2048].copy_from_slice(data);
            self.rom[2048..3072].copy_from_slice(data);
            self.rom[3072..4096].copy_from_slice(data);
        } else {
            // روم بحجم غير معروف (نأخذ أول 4K فقط)
            let copy_len = len.min(4096);
            self.rom[..copy_len].copy_from_slice(&data[..copy_len]);
        }
    }

    fn riot_read(&mut self, addr: u16) -> u8 {
        match addr & 0x1F {
            0x00 => self.swcha,
            0x02 => self.swchb,
            0x04 | 0x06 => {
                self.riot_underflow = false;
                self.riot_timer
            }
            0x05 | 0x07 => {
                if self.riot_underflow {
                    0x80
                } else {
                    0x00
                }
            }
            _ => 0,
        }
    }

    fn riot_write(&mut self, addr: u16, value: u8) {
        match addr & 0x1F {
            0x14 => {
                self.riot_timer = value;
                self.riot_prescaler_value = 1;
                self.riot_prescaler = 1;
                self.riot_timer_started = false; // ✅ لا تبدأ العد فوراً
                self.riot_underflow = false;
            }
            0x15 => {
                self.riot_timer = value;
                self.riot_prescaler_value = 8;
                self.riot_prescaler = 8;
                self.riot_timer_started = false;
                self.riot_underflow = false;
            }
            0x16 => {
                self.riot_timer = value;
                self.riot_prescaler_value = 64;
                self.riot_prescaler = 64;
                self.riot_timer_started = false;
                self.riot_underflow = false;
            }
            0x17 => {
                self.riot_timer = value;
                self.riot_prescaler_value = 1024;
                self.riot_prescaler = 1024;
                self.riot_timer_started = false;
                self.riot_underflow = false;
            }
            0x02 => {
                self.riot_regs[2] = value;
            }
            _ => {}
        }
    }

    pub fn tick_riot(&mut self, cycles: u32) {
        for _ in 0..cycles {
            // ✅ انتظر دورة واحدة قبل بدء العد (حسب مواصفات 6532)
            if !self.riot_timer_started {
                self.riot_timer_started = true;
                continue; // استهلك الدورة الأولى دون إنقاص
            }

            if self.riot_prescaler > 0 {
                self.riot_prescaler -= 1;
            }
            if self.riot_prescaler == 0 {
                if self.riot_timer > 0 {
                    self.riot_timer -= 1;
                    self.riot_prescaler = self.riot_prescaler_value;
                } else {
                    self.riot_timer = 0xFF;
                    self.riot_underflow = true;
                    self.riot_prescaler_value = 1;
                    self.riot_prescaler = 1;
                }
            }
        }
    }

    /// ✅ تصحيح: يستخدم البتات 4-7 (Player 0)، وليس 0-3 (Player 1)    
    pub fn set_joystick(&mut self, up: bool, down: bool, left: bool, right: bool) {
        let mut s = self.swcha;
        if up {
            s &= !0x10;
        } else {
            s |= 0x10;
        }
        if down {
            s &= !0x20;
        } else {
            s |= 0x20;
        }
        if left {
            s &= !0x40; // بت 6 = LEFT
        } else {
            s |= 0x40;
        }
        if right {
            s &= !0x80; // بت 7 = RIGHT
        } else {
            s |= 0x80;
        }
        self.swcha = s;
    }

    pub fn set_fire(&mut self, pressed: bool) {
        self.tia.inpt4 = if pressed { 0x00 } else { 0x80 };
    }

    /// Player 2 (bits 0-3 of SWCHA, active-low)
    pub fn set_joystick_p2(&mut self, up: bool, down: bool, left: bool, right: bool) {
        let mut s = self.swcha;
        if up {
            s &= !0x01;
        } else {
            s |= 0x01;
        }
        if down {
            s &= !0x02;
        } else {
            s |= 0x02;
        }
        if left {
            s &= !0x04;
        } else {
            s |= 0x04;
        }
        if right {
            s &= !0x08;
        } else {
            s |= 0x08;
        }
        self.swcha = s;
    }

    pub fn set_fire_p2(&mut self, pressed: bool) {
        self.tia.inpt5 = if pressed { 0x00 } else { 0x80 };
    }

    pub fn set_select(&mut self, pressed: bool) {
        if pressed {
            self.swchb &= !0x02;
        } else {
            self.swchb |= 0x02;
        }
    }

    pub fn set_reset(&mut self, pressed: bool) {
        if pressed {
            self.swchb &= !0x01;
        } else {
            self.swchb |= 0x01;
        }
    }

    pub fn read(&mut self, addr: u16) -> u8 {
        let a = addr & 0x1FFF;
        if (a & 0x1000) != 0 {
            self.rom[(a & 0x0FFF) as usize]
        } else if (a & 0x0080) == 0 {
            self.tia.read_register(a & 0x3F)
        } else if (a & 0x0200) == 0 {
            self.ram[(a & 0x7F) as usize]
        } else {
            self.riot_read(a)
        }
    }

    pub fn write(&mut self, addr: u16, value: u8) {
        let a = addr & 0x1FFF;
        if let Some(f) = self.trace_fn {
            f(a, value, self.tia.scanline, self.tia.cycle_in_scanline);
        }
        if (a & 0x1000) != 0 {
            // ROM is read-only
        } else if (a & 0x0080) == 0 {
            self.tia.write_register(a & 0x3F, value);
        } else if (a & 0x0200) == 0 {
            self.ram[(a & 0x7F) as usize] = value;
        } else {
            self.riot_write(a, value);
        }
    }
}
