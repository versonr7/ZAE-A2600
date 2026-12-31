use crate::memory::Memory;
use crate::tia::SCANLINE_CYCLES;

#[derive(Default, Clone, Copy)]
pub struct Cpu {
    pub a: u8,
    pub x: u8,
    pub y: u8,
    pub sp: u8,
    pub pc: u16,
    pub status: u8,
    pub cycles: u32,
    // --- حقول آلة الحالة (Cycle-Accurate) ---
    pub state: CpuState,
    pub opcode: u8,
    pub pending_write: Option<(u16, u8)>,
}

#[derive(Default, Clone, Copy, PartialEq)]
pub enum CpuState {
    #[default]
    Fetch,
    Execute,
}

impl Cpu {
    pub const fn new() -> Self {
        Self {
            a: 0,
            x: 0,
            y: 0,
            sp: 0xFD,
            pc: 0,
            status: 0x24,
            cycles: 0,
            state: CpuState::Fetch,
            opcode: 0,
            pending_write: None,
        }
    }

    const C: u8 = 0x01;
    const Z: u8 = 0x02;
    const I: u8 = 0x04;
    const D: u8 = 0x08;
    const N: u8 = 0x80;
    const V: u8 = 0x40;

    fn set_flag(&mut self, flag: u8, value: bool) {
        if value {
            self.status |= flag;
        } else {
            self.status &= !flag;
        }
    }

    fn get_flag(&self, flag: u8) -> bool {
        self.status & flag != 0
    }

    fn set_z_n(&mut self, value: u8) {
        self.set_flag(Self::Z, value == 0);
        self.set_flag(Self::N, value & 0x80 != 0);
    }

    fn compare(&mut self, reg: u8, value: u8) {
        let result = reg.wrapping_sub(value);
        self.set_flag(Self::C, reg >= value);
        self.set_z_n(result);
    }

    fn adc(&mut self, value: u8) {
        let carry = self.get_flag(Self::C) as u16;
        let a = self.a as u16;
        let v = value as u16;
        let bin = a + v + carry;
        if (self.status & 0x08) != 0 {
            let mut al = (a & 0x0F) + (v & 0x0F) + carry;
            if al > 0x09 {
                al += 0x06;
            }
            let mut ah = (a >> 4) + (v >> 4) + if al > 0x0F { 1 } else { 0 };
            self.set_flag(Self::Z, (bin & 0xFF) == 0);
            self.set_flag(Self::N, (ah & 0x08) != 0);
            self.set_flag(
                Self::V,
                (!(self.a ^ value) & (self.a ^ ((ah << 4) as u8)) & 0x80) != 0,
            );
            if ah > 0x09 {
                ah += 0x06;
            }
            self.set_flag(Self::C, ah > 0x0F);
            self.a = (((ah << 4) | (al & 0x0F)) & 0xFF) as u8;
        } else {
            self.set_flag(Self::C, bin > 0xFF);
            self.set_flag(
                Self::V,
                (!(self.a ^ value) & (self.a ^ (bin as u8)) & 0x80) != 0,
            );
            self.a = (bin & 0xFF) as u8;
            self.set_z_n(self.a);
        }
    }

    fn sbc(&mut self, value: u8) {
        let borrow = 1 - self.get_flag(Self::C) as i16;
        let a = self.a as i16;
        let v = value as i16;
        let bin = a - v - borrow;
        self.set_flag(Self::C, bin >= 0);
        self.set_flag(
            Self::V,
            ((self.a ^ value) & (self.a ^ (bin as u8)) & 0x80) != 0,
        );
        if (self.status & 0x08) != 0 {
            let mut al = (a & 0x0F) - (v & 0x0F) - borrow;
            if al < 0 {
                al = ((al - 6) & 0x0F) - 0x10;
            }
            let mut ah = (a >> 4) - (v >> 4) + if al < 0 { -1 } else { 0 };
            if ah < 0 {
                ah -= 6;
            }
            self.a = (((ah << 4) | (al & 0x0F)) & 0xFF) as u8;
            self.set_z_n((bin & 0xFF) as u8);
        } else {
            self.a = (bin & 0xFF) as u8;
            self.set_z_n(self.a);
        }
    }

    fn bit(&mut self, value: u8) {
        self.set_flag(Self::Z, (self.a & value) == 0);
        self.set_flag(Self::N, value & 0x80 != 0);
        self.set_flag(Self::V, value & 0x40 != 0);
    }

    fn read_byte(&mut self, mem: &mut Memory, addr: u16) -> u8 {
        mem.read(addr)
    }
    fn write_byte(&mut self, mem: &mut Memory, addr: u16, value: u8) {
        if (addr & 0x1080) == 0 {
            self.pending_write = Some((addr, value));
        } else {
            mem.write(addr, value);
        }
    }

    fn read_word(&mut self, mem: &mut Memory, addr: u16) -> u16 {
        let lo = self.read_byte(mem, addr) as u16;
        let hi = self.read_byte(mem, addr.wrapping_add(1)) as u16;
        (hi << 8) | lo
    }

    fn read_word_zp(&mut self, mem: &mut Memory, addr: u16) -> u16 {
        let lo = self.read_byte(mem, addr & 0xFF) as u16;
        let hi = self.read_byte(mem, addr.wrapping_add(1) & 0xFF) as u16;
        (hi << 8) | lo
    }

    // --- أنماط العنونة ---
    fn immediate(&mut self, mem: &mut Memory) -> u8 {
        let val = self.read_byte(mem, self.pc);
        self.pc = self.pc.wrapping_add(1);
        val
    }

    fn zero_page(&mut self, mem: &mut Memory) -> u16 {
        let addr = self.read_byte(mem, self.pc) as u16;
        self.pc = self.pc.wrapping_add(1);
        addr
    }

    fn absolute(&mut self, mem: &mut Memory) -> u16 {
        let addr = self.read_word(mem, self.pc);
        self.pc = self.pc.wrapping_add(2);
        addr
    }

    fn zero_page_x(&mut self, mem: &mut Memory) -> u16 {
        let base = self.read_byte(mem, self.pc) as u16;
        self.pc = self.pc.wrapping_add(1);
        base.wrapping_add(self.x as u16) & 0xFF
    }

    fn absolute_x(&mut self, mem: &mut Memory) -> (u16, bool) {
        let base = self.read_word(mem, self.pc);
        self.pc = self.pc.wrapping_add(2);
        let addr = base.wrapping_add(self.x as u16);
        let crossed = (base & 0xFF) + (self.x as u16) > 0xFF;
        (addr, crossed)
    }

    fn indirect_x(&mut self, mem: &mut Memory) -> u16 {
        let zp = self.read_byte(mem, self.pc) as u16;
        self.pc = self.pc.wrapping_add(1);
        let addr = (zp.wrapping_add(self.x as u16) & 0xFF) as u16;
        self.read_word_zp(mem, addr)
    }

    fn zero_page_y(&mut self, mem: &mut Memory) -> u16 {
        let base = self.read_byte(mem, self.pc) as u16;
        self.pc = self.pc.wrapping_add(1);
        base.wrapping_add(self.y as u16) & 0xFF
    }

    fn absolute_y(&mut self, mem: &mut Memory) -> (u16, bool) {
        let base = self.read_word(mem, self.pc);
        self.pc = self.pc.wrapping_add(2);
        let addr = base.wrapping_add(self.y as u16);
        let crossed = (base & 0xFF) + (self.y as u16) > 0xFF;
        (addr, crossed)
    }

    fn fetch_relative(&mut self, mem: &mut Memory) -> i8 {
        let offset = self.read_byte(mem, self.pc) as i8;
        self.pc = self.pc.wrapping_add(1);
        offset
    }

    fn indirect_y(&mut self, mem: &mut Memory) -> (u16, bool) {
        let zp = self.read_byte(mem, self.pc) as u16;
        self.pc = self.pc.wrapping_add(1);
        let base = self.read_word_zp(mem, zp);
        let addr = base.wrapping_add(self.y as u16);
        let crossed = (base & 0xFF) + (self.y as u16) > 0xFF;
        (addr, crossed)
    }

    // --- المكدس ---
    fn push_word(&mut self, mem: &mut Memory, value: u16) {
        let hi = (value >> 8) as u8;
        let lo = (value & 0xFF) as u8;
        self.push_byte(mem, hi);
        self.push_byte(mem, lo);
    }

    fn push_byte(&mut self, mem: &mut Memory, value: u8) {
        let addr = 0x100 | self.sp as u16;
        self.write_byte(mem, addr, value);
        self.sp = self.sp.wrapping_sub(1);
    }

    fn pull_word(&mut self, mem: &mut Memory) -> u16 {
        let lo = self.pull_byte(mem) as u16;
        let hi = self.pull_byte(mem) as u16;
        (hi << 8) | lo
    }

    fn pull_byte(&mut self, mem: &mut Memory) -> u8 {
        self.sp = self.sp.wrapping_add(1);
        let addr = 0x100 | self.sp as u16;
        self.read_byte(mem, addr)
    }

    pub fn reset(&mut self, mem: &mut Memory) {
        let lo = mem.read(0xFFFC);
        let hi = mem.read(0xFFFD);
        self.pc = ((hi as u16) << 8) | lo as u16;
        self.sp = 0xFD;
        self.status = 0x24;
        self.state = CpuState::Fetch;
    }

    /// ⚠️ [Cycle-Accurate] تتقدم CPU دورة واحدة، مع مراعاة WSYNC.
    pub fn step_cycle(&mut self, mem: &mut Memory) -> u8 {
        if mem.tia.wsync {
            return 0;
        }

        self.cycles += 1;

        match self.state {
            CpuState::Fetch => {
                self.opcode = self.read_byte(mem, self.pc);
                self.pc = self.pc.wrapping_add(1);
                self.state = CpuState::Execute;
                1
            }
            CpuState::Execute => {
                let total_cycles = self.execute(self.opcode, mem);
                self.state = CpuState::Fetch;
                // ✅ نطرح 1 لأن دورة الجلب تم حسابها بالفعل في حالة Fetch
                total_cycles.saturating_sub(1)
            }
        }
    }

    fn branch(&mut self, mem: &mut Memory, cond: bool) -> u8 {
        let off = self.fetch_relative(mem);
        if cond {
            let old_pc = self.pc;
            self.pc = self.pc.wrapping_add(off as u16);
            let page_crossed = (old_pc & 0xFF00) != (self.pc & 0xFF00);
            3 + page_crossed as u8
        } else {
            2
        }
    }

    fn execute(&mut self, opcode: u8, mem: &mut Memory) -> u8 {
        match opcode {
            0xA9 => {
                let v = self.immediate(mem);
                self.a = v;
                self.set_z_n(v);
                2
            }
            0xA5 => {
                let a = self.zero_page(mem);
                let v = self.read_byte(mem, a);
                self.a = v;
                self.set_z_n(v);
                3
            }
            0xB5 => {
                let a = self.zero_page_x(mem);
                let v = self.read_byte(mem, a);
                self.a = v;
                self.set_z_n(v);
                4
            }
            0xAD => {
                let a = self.absolute(mem);
                let v = self.read_byte(mem, a);
                self.a = v;
                self.set_z_n(v);
                4
            }
            0xBD => {
                let (a, c) = self.absolute_x(mem);
                let v = self.read_byte(mem, a);
                self.a = v;
                self.set_z_n(v);
                4 + c as u8
            }
            0xA1 => {
                let a = self.indirect_x(mem);
                let v = self.read_byte(mem, a);
                self.a = v;
                self.set_z_n(v);
                6
            }
            0xB1 => {
                let (a, c) = self.indirect_y(mem);
                let v = self.read_byte(mem, a);
                self.a = v;
                self.set_z_n(v);
                5 + c as u8
            }
            0x85 => {
                let a = self.zero_page(mem);
                self.write_byte(mem, a, self.a);
                3
            }
            0x95 => {
                let a = self.zero_page_x(mem);
                self.write_byte(mem, a, self.a);
                4
            }
            0x8D => {
                let a = self.absolute(mem);
                self.write_byte(mem, a, self.a);
                4
            }
            0x9D => {
                let (a, c) = self.absolute_x(mem);
                self.write_byte(mem, a, self.a);
                5
            }
            0x81 => {
                let a = self.indirect_x(mem);
                self.write_byte(mem, a, self.a);
                6
            }
            0x91 => {
                let (a, c) = self.indirect_y(mem);
                self.write_byte(mem, a, self.a);
                6
            }
            0x4C => {
                let a = self.absolute(mem);
                self.pc = a;
                3
            }
            0x20 => {
                let target = self.absolute(mem);
                let ret = self.pc.wrapping_sub(1);
                self.push_word(mem, ret);
                self.pc = target;
                6
            }
            0x60 => {
                self.pc = self.pull_word(mem).wrapping_add(1);
                6
            }
            0xF0 => self.branch(mem, self.get_flag(Self::Z)),
            0xD0 => self.branch(mem, !self.get_flag(Self::Z)),
            0x18 => {
                self.set_flag(Self::C, false);
                2
            }
            0x38 => {
                self.set_flag(Self::C, true);
                2
            }
            0xE8 => {
                self.x = self.x.wrapping_add(1);
                self.set_z_n(self.x);
                2
            }
            0xC8 => {
                self.y = self.y.wrapping_add(1);
                self.set_z_n(self.y);
                2
            }
            0xCA => {
                self.x = self.x.wrapping_sub(1);
                self.set_z_n(self.x);
                2
            }
            0x88 => {
                self.y = self.y.wrapping_sub(1);
                self.set_z_n(self.y);
                2
            }
            0xC9 => {
                let v = self.immediate(mem);
                self.compare(self.a, v);
                2
            }
            0xC5 => {
                let a = self.zero_page(mem);
                let v = self.read_byte(mem, a);
                self.compare(self.a, v);
                3
            }
            0xCD => {
                let a = self.absolute(mem);
                let v = self.read_byte(mem, a);
                self.compare(self.a, v);
                4
            }
            0xE0 => {
                let v = self.immediate(mem);
                self.compare(self.x, v);
                2
            }
            0xE4 => {
                let a = self.zero_page(mem);
                let v = self.read_byte(mem, a);
                self.compare(self.x, v);
                3
            }
            0xC0 => {
                let v = self.immediate(mem);
                self.compare(self.y, v);
                2
            }
            0xC4 => {
                let a = self.zero_page(mem);
                let v = self.read_byte(mem, a);
                self.compare(self.y, v);
                3
            }
            0x29 => {
                let v = self.immediate(mem);
                self.a &= v;
                self.set_z_n(self.a);
                2
            }
            0x25 => {
                let a = self.zero_page(mem);
                let v = self.read_byte(mem, a);
                self.a &= v;
                self.set_z_n(self.a);
                3
            }
            0x2D => {
                let a = self.absolute(mem);
                let v = self.read_byte(mem, a);
                self.a &= v;
                self.set_z_n(self.a);
                4
            }
            0x09 => {
                let v = self.immediate(mem);
                self.a |= v;
                self.set_z_n(self.a);
                2
            }
            0x05 => {
                let a = self.zero_page(mem);
                let v = self.read_byte(mem, a);
                self.a |= v;
                self.set_z_n(self.a);
                3
            }
            0x0D => {
                let a = self.absolute(mem);
                let v = self.read_byte(mem, a);
                self.a |= v;
                self.set_z_n(self.a);
                4
            }
            0x49 => {
                let v = self.immediate(mem);
                self.a ^= v;
                self.set_z_n(self.a);
                2
            }
            0x45 => {
                let a = self.zero_page(mem);
                let v = self.read_byte(mem, a);
                self.a ^= v;
                self.set_z_n(self.a);
                3
            }
            0x4D => {
                let a = self.absolute(mem);
                let v = self.read_byte(mem, a);
                self.a ^= v;
                self.set_z_n(self.a);
                4
            }
            0xE6 => {
                let a = self.zero_page(mem);
                let v = self.read_byte(mem, a).wrapping_add(1);
                self.write_byte(mem, a, v);
                self.set_z_n(v);
                5
            }
            0xEE => {
                let a = self.absolute(mem);
                let v = self.read_byte(mem, a).wrapping_add(1);
                self.write_byte(mem, a, v);
                self.set_z_n(v);
                6
            }
            0xC6 => {
                let a = self.zero_page(mem);
                let v = self.read_byte(mem, a).wrapping_sub(1);
                self.write_byte(mem, a, v);
                self.set_z_n(v);
                5
            }
            0xCE => {
                let a = self.absolute(mem);
                let v = self.read_byte(mem, a).wrapping_sub(1);
                self.write_byte(mem, a, v);
                self.set_z_n(v);
                6
            }
            0x6C => {
                let addr_ptr = self.absolute(mem);
                let lo = self.read_byte(mem, addr_ptr) as u16;
                let hi_addr = if (addr_ptr & 0x00FF) == 0x00FF {
                    addr_ptr & 0xFF00
                } else {
                    addr_ptr.wrapping_add(1)
                };
                let hi = self.read_byte(mem, hi_addr) as u16;
                self.pc = (hi << 8) | lo;
                5
            }
            0xAA => {
                self.x = self.a;
                self.set_z_n(self.x);
                2
            }
            0xA8 => {
                self.y = self.a;
                self.set_z_n(self.y);
                2
            }
            0x8A => {
                self.a = self.x;
                self.set_z_n(self.a);
                2
            }
            0x98 => {
                self.a = self.y;
                self.set_z_n(self.a);
                2
            }
            0xBA => {
                self.x = self.sp;
                self.set_z_n(self.x);
                2
            }
            0x9A => {
                self.sp = self.x;
                2
            }
            0x48 => {
                self.push_byte(mem, self.a);
                3
            }
            0x68 => {
                self.a = self.pull_byte(mem);
                self.set_z_n(self.a);
                4
            }
            0x08 => {
                self.push_byte(mem, self.status | 0x10);
                3
            }
            0x28 => {
                self.status = self.pull_byte(mem);
                4
            }
            0x69 => {
                let v = self.immediate(mem);
                self.adc(v);
                2
            }
            0x65 => {
                let a = self.zero_page(mem);
                let v = self.read_byte(mem, a);
                self.adc(v);
                3
            }
            0x75 => {
                let a = self.zero_page_x(mem);
                let v = self.read_byte(mem, a);
                self.adc(v);
                4
            }
            0x6D => {
                let a = self.absolute(mem);
                let v = self.read_byte(mem, a);
                self.adc(v);
                4
            }
            0x7D => {
                let (a, c) = self.absolute_x(mem);
                let v = self.read_byte(mem, a);
                self.adc(v);
                4 + c as u8
            }
            0x79 => {
                let (a, c) = self.absolute_y(mem);
                let v = self.read_byte(mem, a);
                self.adc(v);
                4 + c as u8
            }
            0x61 => {
                let a = self.indirect_x(mem);
                let v = self.read_byte(mem, a);
                self.adc(v);
                6
            }
            0x71 => {
                let (a, c) = self.indirect_y(mem);
                let v = self.read_byte(mem, a);
                self.adc(v);
                5 + c as u8
            }
            0xE9 => {
                let v = self.immediate(mem);
                self.sbc(v);
                2
            }
            0xE5 => {
                let a = self.zero_page(mem);
                let v = self.read_byte(mem, a);
                self.sbc(v);
                3
            }
            0xF5 => {
                let a = self.zero_page_x(mem);
                let v = self.read_byte(mem, a);
                self.sbc(v);
                4
            }
            0xED => {
                let a = self.absolute(mem);
                let v = self.read_byte(mem, a);
                self.sbc(v);
                4
            }
            0xFD => {
                let (a, c) = self.absolute_x(mem);
                let v = self.read_byte(mem, a);
                self.sbc(v);
                4 + c as u8
            }
            0xF9 => {
                let (a, c) = self.absolute_y(mem);
                let v = self.read_byte(mem, a);
                self.sbc(v);
                4 + c as u8
            }
            0xE1 => {
                let a = self.indirect_x(mem);
                let v = self.read_byte(mem, a);
                self.sbc(v);
                6
            }
            0xF1 => {
                let (a, c) = self.indirect_y(mem);
                let v = self.read_byte(mem, a);
                self.sbc(v);
                5 + c as u8
            }
            0x24 => {
                let a = self.zero_page(mem);
                let v = self.read_byte(mem, a);
                self.bit(v);
                3
            }
            0x2C => {
                let a = self.absolute(mem);
                let v = self.read_byte(mem, a);
                self.bit(v);
                4
            }
            0x10 => self.branch(mem, !self.get_flag(Self::N)),
            0x30 => self.branch(mem, self.get_flag(Self::N)),
            0x50 => self.branch(mem, !self.get_flag(Self::V)),
            0x70 => self.branch(mem, self.get_flag(Self::V)),
            0x90 => self.branch(mem, !self.get_flag(Self::C)),
            0xB0 => self.branch(mem, self.get_flag(Self::C)),
            0xA2 => {
                let v = self.immediate(mem);
                self.x = v;
                self.set_z_n(v);
                2
            }
            0xA6 => {
                let a = self.zero_page(mem);
                let v = self.read_byte(mem, a);
                self.x = v;
                self.set_z_n(v);
                3
            }
            0xB6 => {
                let a = self.zero_page_y(mem);
                let v = self.read_byte(mem, a);
                self.x = v;
                self.set_z_n(v);
                4
            }
            0xAE => {
                let a = self.absolute(mem);
                let v = self.read_byte(mem, a);
                self.x = v;
                self.set_z_n(v);
                4
            }
            0xBE => {
                let (a, c) = self.absolute_y(mem);
                let v = self.read_byte(mem, a);
                self.x = v;
                self.set_z_n(v);
                4 + c as u8
            }
            0xA0 => {
                let v = self.immediate(mem);
                self.y = v;
                self.set_z_n(v);
                2
            }
            0xA4 => {
                let a = self.zero_page(mem);
                let v = self.read_byte(mem, a);
                self.y = v;
                self.set_z_n(v);
                3
            }
            0xB4 => {
                let a = self.zero_page_x(mem);
                let v = self.read_byte(mem, a);
                self.y = v;
                self.set_z_n(v);
                4
            }
            0xAC => {
                let a = self.absolute(mem);
                let v = self.read_byte(mem, a);
                self.y = v;
                self.set_z_n(v);
                4
            }
            0xBC => {
                let (a, c) = self.absolute_x(mem);
                let v = self.read_byte(mem, a);
                self.y = v;
                self.set_z_n(v);
                4 + c as u8
            }
            0x86 => {
                let a = self.zero_page(mem);
                self.write_byte(mem, a, self.x);
                3
            }
            0x96 => {
                let a = self.zero_page_y(mem);
                self.write_byte(mem, a, self.x);
                4
            }
            0x8E => {
                let a = self.absolute(mem);
                self.write_byte(mem, a, self.x);
                4
            }
            0x84 => {
                let a = self.zero_page(mem);
                self.write_byte(mem, a, self.y);
                3
            }
            0x94 => {
                let a = self.zero_page_x(mem);
                self.write_byte(mem, a, self.y);
                4
            }
            0x8C => {
                let a = self.absolute(mem);
                self.write_byte(mem, a, self.y);
                4
            }
            0xF6 => {
                let a = self.zero_page_x(mem);
                let v = self.read_byte(mem, a).wrapping_add(1);
                self.write_byte(mem, a, v);
                self.set_z_n(v);
                6
            }
            0xFE => {
                let (a, c) = self.absolute_x(mem);
                let v = self.read_byte(mem, a).wrapping_add(1);
                self.write_byte(mem, a, v);
                self.set_z_n(v);
                7
            }
            0xD6 => {
                let a = self.zero_page_x(mem);
                let v = self.read_byte(mem, a).wrapping_sub(1);
                self.write_byte(mem, a, v);
                self.set_z_n(v);
                6
            }
            0xDE => {
                let (a, c) = self.absolute_x(mem);
                let v = self.read_byte(mem, a).wrapping_sub(1);
                self.write_byte(mem, a, v);
                self.set_z_n(v);
                7
            }
            0x0A => {
                self.set_flag(Self::C, self.a & 0x80 != 0);
                self.a <<= 1;
                self.set_z_n(self.a);
                2
            }
            0x06 => {
                let a = self.zero_page(mem);
                let v = self.read_byte(mem, a);
                self.set_flag(Self::C, v & 0x80 != 0);
                let r = v << 1;
                self.write_byte(mem, a, r);
                self.set_z_n(r);
                5
            }
            0x16 => {
                let a = self.zero_page_x(mem);
                let v = self.read_byte(mem, a);
                self.set_flag(Self::C, v & 0x80 != 0);
                let r = v << 1;
                self.write_byte(mem, a, r);
                self.set_z_n(r);
                6
            }
            0x0E => {
                let a = self.absolute(mem);
                let v = self.read_byte(mem, a);
                self.set_flag(Self::C, v & 0x80 != 0);
                let r = v << 1;
                self.write_byte(mem, a, r);
                self.set_z_n(r);
                6
            }
            0x1E => {
                let (a, c) = self.absolute_x(mem);
                let v = self.read_byte(mem, a);
                self.set_flag(Self::C, v & 0x80 != 0);
                let r = v << 1;
                self.write_byte(mem, a, r);
                self.set_z_n(r);
                7
            }
            0x4A => {
                self.set_flag(Self::C, self.a & 1 != 0);
                self.a >>= 1;
                self.set_z_n(self.a);
                2
            }
            0x46 => {
                let a = self.zero_page(mem);
                let v = self.read_byte(mem, a);
                self.set_flag(Self::C, v & 1 != 0);
                let r = v >> 1;
                self.write_byte(mem, a, r);
                self.set_z_n(r);
                5
            }
            0x56 => {
                let a = self.zero_page_x(mem);
                let v = self.read_byte(mem, a);
                self.set_flag(Self::C, v & 1 != 0);
                let r = v >> 1;
                self.write_byte(mem, a, r);
                self.set_z_n(r);
                6
            }
            0x4E => {
                let a = self.absolute(mem);
                let v = self.read_byte(mem, a);
                self.set_flag(Self::C, v & 1 != 0);
                let r = v >> 1;
                self.write_byte(mem, a, r);
                self.set_z_n(r);
                6
            }
            0x5E => {
                let (a, c) = self.absolute_x(mem);
                let v = self.read_byte(mem, a);
                self.set_flag(Self::C, v & 1 != 0);
                let r = v >> 1;
                self.write_byte(mem, a, r);
                self.set_z_n(r);
                7
            }
            0x2A => {
                let c = self.get_flag(Self::C) as u8;
                self.set_flag(Self::C, self.a & 0x80 != 0);
                self.a = (self.a << 1) | c;
                self.set_z_n(self.a);
                2
            }
            0x26 => {
                let a = self.zero_page(mem);
                let v = self.read_byte(mem, a);
                let c = self.get_flag(Self::C) as u8;
                self.set_flag(Self::C, v & 0x80 != 0);
                let r = (v << 1) | c;
                self.write_byte(mem, a, r);
                self.set_z_n(r);
                5
            }
            0x36 => {
                let a = self.zero_page_x(mem);
                let v = self.read_byte(mem, a);
                let c = self.get_flag(Self::C) as u8;
                self.set_flag(Self::C, v & 0x80 != 0);
                let r = (v << 1) | c;
                self.write_byte(mem, a, r);
                self.set_z_n(r);
                6
            }
            0x2E => {
                let a = self.absolute(mem);
                let v = self.read_byte(mem, a);
                let c = self.get_flag(Self::C) as u8;
                self.set_flag(Self::C, v & 0x80 != 0);
                let r = (v << 1) | c;
                self.write_byte(mem, a, r);
                self.set_z_n(r);
                6
            }
            0x3E => {
                let (a, c2) = self.absolute_x(mem);
                let v = self.read_byte(mem, a);
                let c = self.get_flag(Self::C) as u8;
                self.set_flag(Self::C, v & 0x80 != 0);
                let r = (v << 1) | c;
                self.write_byte(mem, a, r);
                self.set_z_n(r);
                7
            }
            0x6A => {
                let c = self.get_flag(Self::C) as u8;
                self.set_flag(Self::C, self.a & 1 != 0);
                self.a = (self.a >> 1) | (c << 7);
                self.set_z_n(self.a);
                2
            }
            0x66 => {
                let a = self.zero_page(mem);
                let v = self.read_byte(mem, a);
                let c = self.get_flag(Self::C) as u8;
                self.set_flag(Self::C, v & 1 != 0);
                let r = (v >> 1) | (c << 7);
                self.write_byte(mem, a, r);
                self.set_z_n(r);
                5
            }
            0x76 => {
                let a = self.zero_page_x(mem);
                let v = self.read_byte(mem, a);
                let c = self.get_flag(Self::C) as u8;
                self.set_flag(Self::C, v & 1 != 0);
                let r = (v >> 1) | (c << 7);
                self.write_byte(mem, a, r);
                self.set_z_n(r);
                6
            }
            0x6E => {
                let a = self.absolute(mem);
                let v = self.read_byte(mem, a);
                let c = self.get_flag(Self::C) as u8;
                self.set_flag(Self::C, v & 1 != 0);
                let r = (v >> 1) | (c << 7);
                self.write_byte(mem, a, r);
                self.set_z_n(r);
                6
            }
            0x7E => {
                let (a, c2) = self.absolute_x(mem);
                let v = self.read_byte(mem, a);
                let c = self.get_flag(Self::C) as u8;
                self.set_flag(Self::C, v & 1 != 0);
                let r = (v >> 1) | (c << 7);
                self.write_byte(mem, a, r);
                self.set_z_n(r);
                7
            }
            0x58 => {
                self.set_flag(Self::I, false);
                2
            }
            0x78 => {
                self.set_flag(Self::I, true);
                2
            }
            0xB8 => {
                self.set_flag(Self::V, false);
                2
            }
            0xEA => 2,
            0x00 => {
                let pc_after = self.pc.wrapping_add(1);
                self.push_word(mem, pc_after);
                self.push_byte(mem, self.status | 0x10);
                self.set_flag(Self::I, true);
                self.pc = self.read_word(mem, 0xFFFE);
                7
            }
            0x40 => {
                self.status = self.pull_byte(mem);
                self.pc = self.pull_word(mem);
                6
            }
            0xB9 => {
                let (a, c) = self.absolute_y(mem);
                let v = self.read_byte(mem, a);
                self.a = v;
                self.set_z_n(v);
                4 + c as u8
            }
            0x99 => {
                let (a, c) = self.absolute_y(mem);
                self.write_byte(mem, a, self.a);
                5
            }
            0xD5 => {
                let a = self.zero_page_x(mem);
                let v = self.read_byte(mem, a);
                self.compare(self.a, v);
                4
            }
            0xDD => {
                let (a, c) = self.absolute_x(mem);
                let v = self.read_byte(mem, a);
                self.compare(self.a, v);
                4 + c as u8
            }
            0xD9 => {
                let (a, c) = self.absolute_y(mem);
                let v = self.read_byte(mem, a);
                self.compare(self.a, v);
                4 + c as u8
            }
            0xC1 => {
                let a = self.indirect_x(mem);
                let v = self.read_byte(mem, a);
                self.compare(self.a, v);
                6
            }
            0xD1 => {
                let (a, c) = self.indirect_y(mem);
                let v = self.read_byte(mem, a);
                self.compare(self.a, v);
                5 + c as u8
            }
            0xEC => {
                let a = self.absolute(mem);
                let v = self.read_byte(mem, a);
                self.compare(self.x, v);
                4
            }
            0xCC => {
                let a = self.absolute(mem);
                let v = self.read_byte(mem, a);
                self.compare(self.y, v);
                4
            }
            0x35 => {
                let a = self.zero_page_x(mem);
                let v = self.read_byte(mem, a);
                self.a &= v;
                self.set_z_n(self.a);
                4
            }
            0x3D => {
                let (a, c) = self.absolute_x(mem);
                let v = self.read_byte(mem, a);
                self.a &= v;
                self.set_z_n(self.a);
                4 + c as u8
            }
            0x39 => {
                let (a, c) = self.absolute_y(mem);
                let v = self.read_byte(mem, a);
                self.a &= v;
                self.set_z_n(self.a);
                4 + c as u8
            }
            0x21 => {
                let a = self.indirect_x(mem);
                let v = self.read_byte(mem, a);
                self.a &= v;
                self.set_z_n(self.a);
                6
            }
            0x31 => {
                let (a, c) = self.indirect_y(mem);
                let v = self.read_byte(mem, a);
                self.a &= v;
                self.set_z_n(self.a);
                5 + c as u8
            }
            0x15 => {
                let a = self.zero_page_x(mem);
                let v = self.read_byte(mem, a);
                self.a |= v;
                self.set_z_n(self.a);
                4
            }
            0x1D => {
                let (a, c) = self.absolute_x(mem);
                let v = self.read_byte(mem, a);
                self.a |= v;
                self.set_z_n(self.a);
                4 + c as u8
            }
            0x19 => {
                let (a, c) = self.absolute_y(mem);
                let v = self.read_byte(mem, a);
                self.a |= v;
                self.set_z_n(self.a);
                4 + c as u8
            }
            0x01 => {
                let a = self.indirect_x(mem);
                let v = self.read_byte(mem, a);
                self.a |= v;
                self.set_z_n(self.a);
                6
            }
            0x11 => {
                let (a, c) = self.indirect_y(mem);
                let v = self.read_byte(mem, a);
                self.a |= v;
                self.set_z_n(self.a);
                5 + c as u8
            }
            0x55 => {
                let a = self.zero_page_x(mem);
                let v = self.read_byte(mem, a);
                self.a ^= v;
                self.set_z_n(self.a);
                4
            }
            0x5D => {
                let (a, c) = self.absolute_x(mem);
                let v = self.read_byte(mem, a);
                self.a ^= v;
                self.set_z_n(self.a);
                4 + c as u8
            }
            0x59 => {
                let (a, c) = self.absolute_y(mem);
                let v = self.read_byte(mem, a);
                self.a ^= v;
                self.set_z_n(self.a);
                4 + c as u8
            }
            0x41 => {
                let a = self.indirect_x(mem);
                let v = self.read_byte(mem, a);
                self.a ^= v;
                self.set_z_n(self.a);
                6
            }
            0x51 => {
                let (a, c) = self.indirect_y(mem);
                let v = self.read_byte(mem, a);
                self.a ^= v;
                self.set_z_n(self.a);
                5 + c as u8
            }
            0xD8 => {
                self.set_flag(Self::D, false);
                2
            }
            0xF8 => {
                self.set_flag(Self::D, true);
                2
            }
            // ===== الأوبكودات غير الرسمية (Illegal Opcodes) =====
            // LAX (LDA + LDX)
            0xA7 => {
                let a = self.zero_page(mem);
                let v = self.read_byte(mem, a);
                self.a = v;
                self.x = v;
                self.set_z_n(v);
                3
            }
            0xB7 => {
                let a = self.zero_page_y(mem);
                let v = self.read_byte(mem, a);
                self.a = v;
                self.x = v;
                self.set_z_n(v);
                4
            }
            0xAF => {
                let a = self.absolute(mem);
                let v = self.read_byte(mem, a);
                self.a = v;
                self.x = v;
                self.set_z_n(v);
                4
            }
            0xBF => {
                let (a, c) = self.absolute_y(mem);
                let v = self.read_byte(mem, a);
                self.a = v;
                self.x = v;
                self.set_z_n(v);
                4 + c as u8
            }
            0xA3 => {
                let a = self.indirect_x(mem);
                let v = self.read_byte(mem, a);
                self.a = v;
                self.x = v;
                self.set_z_n(v);
                6
            }
            0xB3 => {
                let (a, c) = self.indirect_y(mem);
                let v = self.read_byte(mem, a);
                self.a = v;
                self.x = v;
                self.set_z_n(v);
                5 + c as u8
            }

            // SAX (Store A & X)
            0x87 => {
                let a = self.zero_page(mem);
                self.write_byte(mem, a, self.a & self.x);
                3
            }
            0x97 => {
                let a = self.zero_page_y(mem);
                self.write_byte(mem, a, self.a & self.x);
                4
            }
            0x8F => {
                let a = self.absolute(mem);
                self.write_byte(mem, a, self.a & self.x);
                4
            }
            0x83 => {
                let a = self.indirect_x(mem);
                self.write_byte(mem, a, self.a & self.x);
                6
            }

            // DCP (DEC + CMP)
            0xC7 => {
                let a = self.zero_page(mem);
                let m = self.read_byte(mem, a).wrapping_sub(1);
                self.write_byte(mem, a, m);
                self.compare(self.a, m);
                5
            }
            0xD7 => {
                let a = self.zero_page_x(mem);
                let m = self.read_byte(mem, a).wrapping_sub(1);
                self.write_byte(mem, a, m);
                self.compare(self.a, m);
                6
            }
            0xCF => {
                let a = self.absolute(mem);
                let m = self.read_byte(mem, a).wrapping_sub(1);
                self.write_byte(mem, a, m);
                self.compare(self.a, m);
                6
            }
            0xDF => {
                let (a, c) = self.absolute_x(mem);
                let m = self.read_byte(mem, a).wrapping_sub(1);
                self.write_byte(mem, a, m);
                self.compare(self.a, m);
                7
            }
            0xDB => {
                let (a, c) = self.absolute_y(mem);
                let m = self.read_byte(mem, a).wrapping_sub(1);
                self.write_byte(mem, a, m);
                self.compare(self.a, m);
                7
            }
            0xC3 => {
                let a = self.indirect_x(mem);
                let m = self.read_byte(mem, a).wrapping_sub(1);
                self.write_byte(mem, a, m);
                self.compare(self.a, m);
                8
            }
            0xD3 => {
                let (a, c) = self.indirect_y(mem);
                let m = self.read_byte(mem, a).wrapping_sub(1);
                self.write_byte(mem, a, m);
                self.compare(self.a, m);
                8
            }

            // ISC / ISB (INC + SBC)
            0xE7 => {
                let a = self.zero_page(mem);
                let m = self.read_byte(mem, a).wrapping_add(1);
                self.write_byte(mem, a, m);
                self.sbc(m);
                5
            }
            0xF7 => {
                let a = self.zero_page_x(mem);
                let m = self.read_byte(mem, a).wrapping_add(1);
                self.write_byte(mem, a, m);
                self.sbc(m);
                6
            }
            0xEF => {
                let a = self.absolute(mem);
                let m = self.read_byte(mem, a).wrapping_add(1);
                self.write_byte(mem, a, m);
                self.sbc(m);
                6
            }
            0xFF => {
                let (a, c) = self.absolute_x(mem);
                let m = self.read_byte(mem, a).wrapping_add(1);
                self.write_byte(mem, a, m);
                self.sbc(m);
                7
            }
            0xFB => {
                let (a, c) = self.absolute_y(mem);
                let m = self.read_byte(mem, a).wrapping_add(1);
                self.write_byte(mem, a, m);
                self.sbc(m);
                7
            }
            0xE3 => {
                let a = self.indirect_x(mem);
                let m = self.read_byte(mem, a).wrapping_add(1);
                self.write_byte(mem, a, m);
                self.sbc(m);
                8
            }
            0xF3 => {
                let (a, c) = self.indirect_y(mem);
                let m = self.read_byte(mem, a).wrapping_add(1);
                self.write_byte(mem, a, m);
                self.sbc(m);
                8
            }

            // SLO (ASL + ORA)
            0x07 => {
                let a = self.zero_page(mem);
                let m = self.read_byte(mem, a);
                self.set_flag(Self::C, m & 0x80 != 0);
                let r = m << 1;
                self.write_byte(mem, a, r);
                self.a |= r;
                self.set_z_n(self.a);
                5
            }
            0x17 => {
                let a = self.zero_page_x(mem);
                let m = self.read_byte(mem, a);
                self.set_flag(Self::C, m & 0x80 != 0);
                let r = m << 1;
                self.write_byte(mem, a, r);
                self.a |= r;
                self.set_z_n(self.a);
                6
            }
            0x0F => {
                let a = self.absolute(mem);
                let m = self.read_byte(mem, a);
                self.set_flag(Self::C, m & 0x80 != 0);
                let r = m << 1;
                self.write_byte(mem, a, r);
                self.a |= r;
                self.set_z_n(self.a);
                6
            }
            0x1F => {
                let (a, c) = self.absolute_x(mem);
                let m = self.read_byte(mem, a);
                self.set_flag(Self::C, m & 0x80 != 0);
                let r = m << 1;
                self.write_byte(mem, a, r);
                self.a |= r;
                self.set_z_n(self.a);
                7
            }
            0x1B => {
                let (a, c) = self.absolute_y(mem);
                let m = self.read_byte(mem, a);
                self.set_flag(Self::C, m & 0x80 != 0);
                let r = m << 1;
                self.write_byte(mem, a, r);
                self.a |= r;
                self.set_z_n(self.a);
                7
            }
            0x03 => {
                let a = self.indirect_x(mem);
                let m = self.read_byte(mem, a);
                self.set_flag(Self::C, m & 0x80 != 0);
                let r = m << 1;
                self.write_byte(mem, a, r);
                self.a |= r;
                self.set_z_n(self.a);
                8
            }
            0x13 => {
                let (a, c) = self.indirect_y(mem);
                let m = self.read_byte(mem, a);
                self.set_flag(Self::C, m & 0x80 != 0);
                let r = m << 1;
                self.write_byte(mem, a, r);
                self.a |= r;
                self.set_z_n(self.a);
                8
            }

            // RLA (ROL + AND)
            0x27 => {
                let a = self.zero_page(mem);
                let m = self.read_byte(mem, a);
                let c = self.get_flag(Self::C) as u8;
                self.set_flag(Self::C, m & 0x80 != 0);
                let r = (m << 1) | c;
                self.write_byte(mem, a, r);
                self.a &= r;
                self.set_z_n(self.a);
                5
            }
            0x37 => {
                let a = self.zero_page_x(mem);
                let m = self.read_byte(mem, a);
                let c = self.get_flag(Self::C) as u8;
                self.set_flag(Self::C, m & 0x80 != 0);
                let r = (m << 1) | c;
                self.write_byte(mem, a, r);
                self.a &= r;
                self.set_z_n(self.a);
                6
            }
            0x2F => {
                let a = self.absolute(mem);
                let m = self.read_byte(mem, a);
                let c = self.get_flag(Self::C) as u8;
                self.set_flag(Self::C, m & 0x80 != 0);
                let r = (m << 1) | c;
                self.write_byte(mem, a, r);
                self.a &= r;
                self.set_z_n(self.a);
                6
            }
            0x3F => {
                let (a, c2) = self.absolute_x(mem);
                let m = self.read_byte(mem, a);
                let c = self.get_flag(Self::C) as u8;
                self.set_flag(Self::C, m & 0x80 != 0);
                let r = (m << 1) | c;
                self.write_byte(mem, a, r);
                self.a &= r;
                self.set_z_n(self.a);
                7
            }
            0x3B => {
                let (a, c2) = self.absolute_y(mem);
                let m = self.read_byte(mem, a);
                let c = self.get_flag(Self::C) as u8;
                self.set_flag(Self::C, m & 0x80 != 0);
                let r = (m << 1) | c;
                self.write_byte(mem, a, r);
                self.a &= r;
                self.set_z_n(self.a);
                7
            }
            0x23 => {
                let a = self.indirect_x(mem);
                let m = self.read_byte(mem, a);
                let c = self.get_flag(Self::C) as u8;
                self.set_flag(Self::C, m & 0x80 != 0);
                let r = (m << 1) | c;
                self.write_byte(mem, a, r);
                self.a &= r;
                self.set_z_n(self.a);
                8
            }
            0x33 => {
                let (a, c2) = self.indirect_y(mem);
                let m = self.read_byte(mem, a);
                let c = self.get_flag(Self::C) as u8;
                self.set_flag(Self::C, m & 0x80 != 0);
                let r = (m << 1) | c;
                self.write_byte(mem, a, r);
                self.a &= r;
                self.set_z_n(self.a);
                8
            }

            // SRE (LSR + EOR)
            0x47 => {
                let a = self.zero_page(mem);
                let m = self.read_byte(mem, a);
                self.set_flag(Self::C, m & 1 != 0);
                let r = m >> 1;
                self.write_byte(mem, a, r);
                self.a ^= r;
                self.set_z_n(self.a);
                5
            }
            0x57 => {
                let a = self.zero_page_x(mem);
                let m = self.read_byte(mem, a);
                self.set_flag(Self::C, m & 1 != 0);
                let r = m >> 1;
                self.write_byte(mem, a, r);
                self.a ^= r;
                self.set_z_n(self.a);
                6
            }
            0x4F => {
                let a = self.absolute(mem);
                let m = self.read_byte(mem, a);
                self.set_flag(Self::C, m & 1 != 0);
                let r = m >> 1;
                self.write_byte(mem, a, r);
                self.a ^= r;
                self.set_z_n(self.a);
                6
            }
            0x5F => {
                let (a, c) = self.absolute_x(mem);
                let m = self.read_byte(mem, a);
                self.set_flag(Self::C, m & 1 != 0);
                let r = m >> 1;
                self.write_byte(mem, a, r);
                self.a ^= r;
                self.set_z_n(self.a);
                7
            }
            0x5B => {
                let (a, c) = self.absolute_y(mem);
                let m = self.read_byte(mem, a);
                self.set_flag(Self::C, m & 1 != 0);
                let r = m >> 1;
                self.write_byte(mem, a, r);
                self.a ^= r;
                self.set_z_n(self.a);
                7
            }
            0x43 => {
                let a = self.indirect_x(mem);
                let m = self.read_byte(mem, a);
                self.set_flag(Self::C, m & 1 != 0);
                let r = m >> 1;
                self.write_byte(mem, a, r);
                self.a ^= r;
                self.set_z_n(self.a);
                8
            }
            0x53 => {
                let (a, c) = self.indirect_y(mem);
                let m = self.read_byte(mem, a);
                self.set_flag(Self::C, m & 1 != 0);
                let r = m >> 1;
                self.write_byte(mem, a, r);
                self.a ^= r;
                self.set_z_n(self.a);
                8
            }

            // RRA (ROR + ADC)
            0x67 => {
                let a = self.zero_page(mem);
                let m = self.read_byte(mem, a);
                let c = self.get_flag(Self::C) as u8;
                self.set_flag(Self::C, m & 1 != 0);
                let r = (m >> 1) | (c << 7);
                self.write_byte(mem, a, r);
                self.adc(r);
                5
            }
            0x77 => {
                let a = self.zero_page_x(mem);
                let m = self.read_byte(mem, a);
                let c = self.get_flag(Self::C) as u8;
                self.set_flag(Self::C, m & 1 != 0);
                let r = (m >> 1) | (c << 7);
                self.write_byte(mem, a, r);
                self.adc(r);
                6
            }
            0x6F => {
                let a = self.absolute(mem);
                let m = self.read_byte(mem, a);
                let c = self.get_flag(Self::C) as u8;
                self.set_flag(Self::C, m & 1 != 0);
                let r = (m >> 1) | (c << 7);
                self.write_byte(mem, a, r);
                self.adc(r);
                6
            }
            0x7F => {
                let (a, c2) = self.absolute_x(mem);
                let m = self.read_byte(mem, a);
                let c = self.get_flag(Self::C) as u8;
                self.set_flag(Self::C, m & 1 != 0);
                let r = (m >> 1) | (c << 7);
                self.write_byte(mem, a, r);
                self.adc(r);
                7
            }
            0x7B => {
                let (a, c2) = self.absolute_y(mem);
                let m = self.read_byte(mem, a);
                let c = self.get_flag(Self::C) as u8;
                self.set_flag(Self::C, m & 1 != 0);
                let r = (m >> 1) | (c << 7);
                self.write_byte(mem, a, r);
                self.adc(r);
                7
            }
            0x63 => {
                let a = self.indirect_x(mem);
                let m = self.read_byte(mem, a);
                let c = self.get_flag(Self::C) as u8;
                self.set_flag(Self::C, m & 1 != 0);
                let r = (m >> 1) | (c << 7);
                self.write_byte(mem, a, r);
                self.adc(r);
                8
            }
            0x73 => {
                let (a, c2) = self.indirect_y(mem);
                let m = self.read_byte(mem, a);
                let c = self.get_flag(Self::C) as u8;
                self.set_flag(Self::C, m & 1 != 0);
                let r = (m >> 1) | (c << 7);
                self.write_byte(mem, a, r);
                self.adc(r);
                8
            }

            // SBC Immediate (Illegal)
            0xEB => {
                let v = self.immediate(mem);
                self.sbc(v);
                2
            }
            _ => 2,
        }
    }

    /// ⚠️ [Cycle-Accurate] تشغيل عدد من دورات CPU مع قفل الساعة مع TIA.
    pub fn run_for_cycles(&mut self, mem: &mut Memory, target_cpu_cycles: u32) -> u32 {
        let mut total_cpu = 0;
        while total_cpu < target_cpu_cycles {
            if mem.tia.wsync {
                // ✅ WSYNC نشط: TIA تتقدم حتى نهاية السطر، وCPU متوقف.
                if mem.tia.cycle_in_scanline > 0 {
                    let remaining_tia = SCANLINE_CYCLES - mem.tia.cycle_in_scanline;
                    let stalled_cpu = (remaining_tia + 2) / 3;
                    mem.tia.tick_cycle(remaining_tia);
                    mem.tick_riot(stalled_cpu);
                    total_cpu += stalled_cpu;
                }
                mem.tia.wsync = false;
            } else {
                let cpu_cycles = self.step_cycle(mem) as u32;
                if cpu_cycles > 0 {
                    // ✅ كل دورة CPU = 3 دورات TIA
                    mem.tia.tick_cycle(cpu_cycles * 3);
                    mem.tick_riot(cpu_cycles);
                    if let Some((addr, val)) = self.pending_write.take() {
                        mem.write(addr, val);
                    }
                    total_cpu += cpu_cycles;
                }
            }
        }
        total_cpu
    }

    /// تشغيل إطار كامل (19912 دورة CPU).
    pub fn run_frame(&mut self, mem: &mut Memory) -> u32 {
        self.run_for_cycles(mem, 19912)
    }
} // <-- هذا القوس يغلق impl Cpu
