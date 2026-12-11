#!/usr/bin/env python3
import re

with open('zae-a2600/src/cpu.rs', 'r') as f:
    code = f.read()

# 1. حذف الأوبكودات المكررة (الكتلة الصغيرة قبل الكتلة الكبيرة)
code = re.sub(
    r'// ✅ إضافة التعليمات غير الرسمية \(Illegal Opcodes\) الأكثر استخداماً\n(.*?)// ===== الأوبكودات غير الرسمية \(Illegal Opcodes\) =====',
    '// ===== الأوبكودات غير الرسمية (Illegal Opcodes) =====',
    code, flags=re.DOTALL
)

# 2. تغيير absolute_x / absolute_y / indirect_y لتعيد (u16, bool)
replacements = {
    'fn absolute_x(&mut self, mem: &mut Memory) -> u16 {':
        'fn absolute_x(&mut self, mem: &mut Memory) -> (u16, bool) {',
    'fn absolute_y(&mut self, mem: &mut Memory) -> u16 {':
        'fn absolute_y(&mut self, mem: &mut Memory) -> (u16, bool) {',
    'fn indirect_y(&mut self, mem: &mut Memory) -> u16 {':
        'fn indirect_y(&mut self, mem: &mut Memory) -> (u16, bool) {',
}

for old, new in replacements.items():
    code = code.replace(old, new)

# 3. تعديل محتوى absolute_x
old_abs_x = '''    fn absolute_x(&mut self, mem: &mut Memory) -> (u16, bool) {
        let base = self.read_word(mem, self.pc);
        self.pc = self.pc.wrapping_add(2);
        base.wrapping_add(self.x as u16)
    }'''
new_abs_x = '''    fn absolute_x(&mut self, mem: &mut Memory) -> (u16, bool) {
        let base = self.read_word(mem, self.pc);
        self.pc = self.pc.wrapping_add(2);
        let addr = base.wrapping_add(self.x as u16);
        let crossed = (base & 0xFF) + (self.x as u16) > 0xFF;
        (addr, crossed)
    }'''
code = code.replace(old_abs_x, new_abs_x)

# 4. تعديل محتوى absolute_y
old_abs_y = '''    fn absolute_y(&mut self, mem: &mut Memory) -> (u16, bool) {
        let base = self.read_word(mem, self.pc);
        self.pc = self.pc.wrapping_add(2);
        base.wrapping_add(self.y as u16)
    }'''
new_abs_y = '''    fn absolute_y(&mut self, mem: &mut Memory) -> (u16, bool) {
        let base = self.read_word(mem, self.pc);
        self.pc = self.pc.wrapping_add(2);
        let addr = base.wrapping_add(self.y as u16);
        let crossed = (base & 0xFF) + (self.y as u16) > 0xFF;
        (addr, crossed)
    }'''
code = code.replace(old_abs_y, new_abs_y)

# 5. تعديل محتوى indirect_y
old_ind_y = '''    fn indirect_y(&mut self, mem: &mut Memory) -> (u16, bool) {
        let zp = self.read_byte(mem, self.pc) as u16;
        self.pc = self.pc.wrapping_add(1);
        let base = self.read_word(mem, zp);
        base.wrapping_add(self.y as u16)
    }'''
new_ind_y = '''    fn indirect_y(&mut self, mem: &mut Memory) -> (u16, bool) {
        let zp = self.read_byte(mem, self.pc) as u16;
        self.pc = self.pc.wrapping_add(1);
        let base = self.read_word(mem, zp);
        let addr = base.wrapping_add(self.y as u16);
        let crossed = (base & 0xFF) + (self.y as u16) > 0xFF;
        (addr, crossed)
    }'''
code = code.replace(old_ind_y, new_ind_y)

# 6. تعديل كل الأوبكودات اللي تستخدم absolute_x / absolute_y / indirect_y
# LDA
code = code.replace(
    '0xBD => { let a = self.absolute_x(mem); let v = self.read_byte(mem, a); self.a = v; self.set_z_n(v); 4 }',
    '0xBD => { let (a, c) = self.absolute_x(mem); let v = self.read_byte(mem, a); self.a = v; self.set_z_n(v); 4 + c as u8 }'
)
code = code.replace(
    '0xB9 => { let a = self.absolute_y(mem); let v = self.read_byte(mem, a); self.a = v; self.set_z_n(v); 4 }',
    '0xB9 => { let (a, c) = self.absolute_y(mem); let v = self.read_byte(mem, a); self.a = v; self.set_z_n(v); 4 + c as u8 }'
)
code = code.replace(
    '0xB1 => { let a = self.indirect_y(mem); let v = self.read_byte(mem, a); self.a = v; self.set_z_n(v); 5 }',
    '0xB1 => { let (a, c) = self.indirect_y(mem); let v = self.read_byte(mem, a); self.a = v; self.set_z_n(v); 5 + c as u8 }'
)

# STA (ما يأثر على timing القراءة)
code = code.replace(
    '0x9D => { let a = self.absolute_x(mem); self.write_byte(mem, a, self.a); 5 }',
    '0x9D => { let (a, c) = self.absolute_x(mem); self.write_byte(mem, a, self.a); 5 }'
)
code = code.replace(
    '0x99 => { let a = self.absolute_y(mem); self.write_byte(mem, a, self.a); 5 }',
    '0x99 => { let (a, c) = self.absolute_y(mem); self.write_byte(mem, a, self.a); 5 }'
)
code = code.replace(
    '0x91 => { let a = self.indirect_y(mem); self.write_byte(mem, a, self.a); 6 }',
    '0x91 => { let (a, c) = self.indirect_y(mem); self.write_byte(mem, a, self.a); 6 }'
)

# LDX
code = code.replace(
    '0xBE => { let a = self.absolute_y(mem); let v = self.read_byte(mem, a); self.x = v; self.set_z_n(v); 4 }',
    '0xBE => { let (a, c) = self.absolute_y(mem); let v = self.read_byte(mem, a); self.x = v; self.set_z_n(v); 4 + c as u8 }'
)

# LDY
code = code.replace(
    '0xBC => { let a = self.absolute_x(mem); let v = self.read_byte(mem, a); self.y = v; self.set_z_n(v); 4 }',
    '0xBC => { let (a, c) = self.absolute_x(mem); let v = self.read_byte(mem, a); self.y = v; self.set_z_n(v); 4 + c as u8 }'
)

# CMP
code = code.replace(
    '0xDD => { let a = self.absolute_x(mem); let v = self.read_byte(mem, a); self.compare(self.a, v); 4 }',
    '0xDD => { let (a, c) = self.absolute_x(mem); let v = self.read_byte(mem, a); self.compare(self.a, v); 4 + c as u8 }'
)
code = code.replace(
    '0xD9 => { let a = self.absolute_y(mem); let v = self.read_byte(mem, a); self.compare(self.a, v); 4 }',
    '0xD9 => { let (a, c) = self.absolute_y(mem); let v = self.read_byte(mem, a); self.compare(self.a, v); 4 + c as u8 }'
)
code = code.replace(
    '0xD1 => { let a = self.indirect_y(mem); let v = self.read_byte(mem, a); self.compare(self.a, v); 5 }',
    '0xD1 => { let (a, c) = self.indirect_y(mem); let v = self.read_byte(mem, a); self.compare(self.a, v); 5 + c as u8 }'
)

# ADC
code = code.replace(
    '0x7D => { let a = self.absolute_x(mem); let v = self.read_byte(mem, a); self.adc(v); 4 }',
    '0x7D => { let (a, c) = self.absolute_x(mem); let v = self.read_byte(mem, a); self.adc(v); 4 + c as u8 }'
)
code = code.replace(
    '0x79 => { let a = self.absolute_y(mem); let v = self.read_byte(mem, a); self.adc(v); 4 }',
    '0x79 => { let (a, c) = self.absolute_y(mem); let v = self.read_byte(mem, a); self.adc(v); 4 + c as u8 }'
)
code = code.replace(
    '0x71 => { let a = self.indirect_y(mem); let v = self.read_byte(mem, a); self.adc(v); 5 }',
    '0x71 => { let (a, c) = self.indirect_y(mem); let v = self.read_byte(mem, a); self.adc(v); 5 + c as u8 }'
)

# SBC
code = code.replace(
    '0xFD => { let a = self.absolute_x(mem); let v = self.read_byte(mem, a); self.sbc(v); 4 }',
    '0xFD => { let (a, c) = self.absolute_x(mem); let v = self.read_byte(mem, a); self.sbc(v); 4 + c as u8 }'
)
code = code.replace(
    '0xF9 => { let a = self.absolute_y(mem); let v = self.read_byte(mem, a); self.sbc(v); 4 }',
    '0xF9 => { let (a, c) = self.absolute_y(mem); let v = self.read_byte(mem, a); self.sbc(v); 4 + c as u8 }'
)
code = code.replace(
    '0xF1 => { let a = self.indirect_y(mem); let v = self.read_byte(mem, a); self.sbc(v); 5 }',
    '0xF1 => { let (a, c) = self.indirect_y(mem); let v = self.read_byte(mem, a); self.sbc(v); 5 + c as u8 }'
)

# AND
code = code.replace(
    '0x3D => { let a = self.absolute_x(mem); let v = self.read_byte(mem, a); self.a &= v; self.set_z_n(self.a); 4 }',
    '0x3D => { let (a, c) = self.absolute_x(mem); let v = self.read_byte(mem, a); self.a &= v; self.set_z_n(self.a); 4 + c as u8 }'
)
code = code.replace(
    '0x39 => { let a = self.absolute_y(mem); let v = self.read_byte(mem, a); self.a &= v; self.set_z_n(self.a); 4 }',
    '0x39 => { let (a, c) = self.absolute_y(mem); let v = self.read_byte(mem, a); self.a &= v; self.set_z_n(self.a); 4 + c as u8 }'
)
code = code.replace(
    '0x31 => { let a = self.indirect_y(mem); let v = self.read_byte(mem, a); self.a &= v; self.set_z_n(self.a); 5 }',
    '0x31 => { let (a, c) = self.indirect_y(mem); let v = self.read_byte(mem, a); self.a &= v; self.set_z_n(self.a); 5 + c as u8 }'
)

# ORA
code = code.replace(
    '0x1D => { let a = self.absolute_x(mem); let v = self.read_byte(mem, a); self.a |= v; self.set_z_n(self.a); 4 }',
    '0x1D => { let (a, c) = self.absolute_x(mem); let v = self.read_byte(mem, a); self.a |= v; self.set_z_n(self.a); 4 + c as u8 }'
)
code = code.replace(
    '0x19 => { let a = self.absolute_y(mem); let v = self.read_byte(mem, a); self.a |= v; self.set_z_n(self.a); 4 }',
    '0x19 => { let (a, c) = self.absolute_y(mem); let v = self.read_byte(mem, a); self.a |= v; self.set_z_n(self.a); 4 + c as u8 }'
)
code = code.replace(
    '0x11 => { let a = self.indirect_y(mem); let v = self.read_byte(mem, a); self.a |= v; self.set_z_n(self.a); 5 }',
    '0x11 => { let (a, c) = self.indirect_y(mem); let v = self.read_byte(mem, a); self.a |= v; self.set_z_n(self.a); 5 + c as u8 }'
)

# EOR
code = code.replace(
    '0x5D => { let a = self.absolute_x(mem); let v = self.read_byte(mem, a); self.a ^= v; self.set_z_n(self.a); 4 }',
    '0x5D => { let (a, c) = self.absolute_x(mem); let v = self.read_byte(mem, a); self.a ^= v; self.set_z_n(self.a); 4 + c as u8 }'
)
code = code.replace(
    '0x59 => { let a = self.absolute_y(mem); let v = self.read_byte(mem, a); self.a ^= v; self.set_z_n(self.a); 4 }',
    '0x59 => { let (a, c) = self.absolute_y(mem); let v = self.read_byte(mem, a); self.a ^= v; self.set_z_n(self.a); 4 + c as u8 }'
)
code = code.replace(
    '0x51 => { let a = self.indirect_y(mem); let v = self.read_byte(mem, a); self.a ^= v; self.set_z_n(self.a); 5 }',
    '0x51 => { let (a, c) = self.indirect_y(mem); let v = self.read_byte(mem, a); self.a ^= v; self.set_z_n(self.a); 5 + c as u8 }'
)

# INC/DEC abs,X (RMW - دائماً 7 دورات)
code = code.replace(
    '0xFE => { let a = self.absolute_x(mem); let v = self.read_byte(mem, a).wrapping_add(1); self.write_byte(mem, a, v); self.set_z_n(v); 7 }',
    '0xFE => { let (a, c) = self.absolute_x(mem); let v = self.read_byte(mem, a).wrapping_add(1); self.write_byte(mem, a, v); self.set_z_n(v); 7 }'
)
code = code.replace(
    '0xDE => { let a = self.absolute_x(mem); let v = self.read_byte(mem, a).wrapping_sub(1); self.write_byte(mem, a, v); self.set_z_n(v); 7 }',
    '0xDE => { let (a, c) = self.absolute_x(mem); let v = self.read_byte(mem, a).wrapping_sub(1); self.write_byte(mem, a, v); self.set_z_n(v); 7 }'
)

# ASL/LSR/ROL/ROR abs,X (RMW - دائماً 7 دورات)
code = code.replace(
    '0x1E => { let a = self.absolute_x(mem); let v = self.read_byte(mem, a); self.set_flag(Self::C, v & 0x80 != 0); let r = v << 1; self.write_byte(mem, a, r); self.set_z_n(r); 7 }',
    '0x1E => { let (a, c) = self.absolute_x(mem); let v = self.read_byte(mem, a); self.set_flag(Self::C, v & 0x80 != 0); let r = v << 1; self.write_byte(mem, a, r); self.set_z_n(r); 7 }'
)
code = code.replace(
    '0x5E => { let a = self.absolute_x(mem); let v = self.read_byte(mem, a); self.set_flag(Self::C, v & 1 != 0); let r = v >> 1; self.write_byte(mem, a, r); self.set_z_n(r); 7 }',
    '0x5E => { let (a, c) = self.absolute_x(mem); let v = self.read_byte(mem, a); self.set_flag(Self::C, v & 1 != 0); let r = v >> 1; self.write_byte(mem, a, r); self.set_z_n(r); 7 }'
)
code = code.replace(
    '0x3E => { let a = self.absolute_x(mem); let v = self.read_byte(mem, a); let c = self.get_flag(Self::C) as u8; self.set_flag(Self::C, v & 0x80 != 0); let r = (v << 1) | c; self.write_byte(mem, a, r); self.set_z_n(r); 7 }',
    '0x3E => { let (a, c2) = self.absolute_x(mem); let v = self.read_byte(mem, a); let c = self.get_flag(Self::C) as u8; self.set_flag(Self::C, v & 0x80 != 0); let r = (v << 1) | c; self.write_byte(mem, a, r); self.set_z_n(r); 7 }'
)
code = code.replace(
    '0x7E => { let a = self.absolute_x(mem); let v = self.read_byte(mem, a); let c = self.get_flag(Self::C) as u8; self.set_flag(Self::C, v & 1 != 0); let r = (v >> 1) | (c << 7); self.write_byte(mem, a, r); self.set_z_n(r); 7 }',
    '0x7E => { let (a, c2) = self.absolute_x(mem); let v = self.read_byte(mem, a); let c = self.get_flag(Self::C) as u8; self.set_flag(Self::C, v & 1 != 0); let r = (v >> 1) | (c << 7); self.write_byte(mem, a, r); self.set_z_n(r); 7 }'
)

# Illegal opcodes - LAX
code = code.replace(
    '0xBF => { let a = self.absolute_y(mem); let v = self.read_byte(mem, a); self.a = v; self.x = v; self.set_z_n(v); 4 }',
    '0xBF => { let (a, c) = self.absolute_y(mem); let v = self.read_byte(mem, a); self.a = v; self.x = v; self.set_z_n(v); 4 + c as u8 }'
)
code = code.replace(
    '0xB3 => { let a = self.indirect_y(mem); let v = self.read_byte(mem, a); self.a = v; self.x = v; self.set_z_n(v); 5 }',
    '0xB3 => { let (a, c) = self.indirect_y(mem); let v = self.read_byte(mem, a); self.a = v; self.x = v; self.set_z_n(v); 5 + c as u8 }'
)

# Illegal opcodes - DCP
code = code.replace(
    '0xDF => { let a = self.absolute_x(mem); let m = self.read_byte(mem, a).wrapping_sub(1); self.write_byte(mem, a, m); self.compare(self.a, m); 7 }',
    '0xDF => { let (a, c) = self.absolute_x(mem); let m = self.read_byte(mem, a).wrapping_sub(1); self.write_byte(mem, a, m); self.compare(self.a, m); 7 }'
)
code = code.replace(
    '0xDB => { let a = self.absolute_y(mem); let m = self.read_byte(mem, a).wrapping_sub(1); self.write_byte(mem, a, m); self.compare(self.a, m); 7 }',
    '0xDB => { let (a, c) = self.absolute_y(mem); let m = self.read_byte(mem, a).wrapping_sub(1); self.write_byte(mem, a, m); self.compare(self.a, m); 7 }'
)
code = code.replace(
    '0xD3 => { let a = self.indirect_y(mem); let m = self.read_byte(mem, a).wrapping_sub(1); self.write_byte(mem, a, m); self.compare(self.a, m); 8 }',
    '0xD3 => { let (a, c) = self.indirect_y(mem); let m = self.read_byte(mem, a).wrapping_sub(1); self.write_byte(mem, a, m); self.compare(self.a, m); 8 }'
)

# Illegal opcodes - ISC
code = code.replace(
    '0xFF => { let a = self.absolute_x(mem); let m = self.read_byte(mem, a).wrapping_add(1); self.write_byte(mem, a, m); self.sbc(m); 7 }',
    '0xFF => { let (a, c) = self.absolute_x(mem); let m = self.read_byte(mem, a).wrapping_add(1); self.write_byte(mem, a, m); self.sbc(m); 7 }'
)
code = code.replace(
    '0xFB => { let a = self.absolute_y(mem); let m = self.read_byte(mem, a).wrapping_add(1); self.write_byte(mem, a, m); self.sbc(m); 7 }',
    '0xFB => { let (a, c) = self.absolute_y(mem); let m = self.read_byte(mem, a).wrapping_add(1); self.write_byte(mem, a, m); self.sbc(m); 7 }'
)
code = code.replace(
    '0xF3 => { let a = self.indirect_y(mem); let m = self.read_byte(mem, a).wrapping_add(1); self.write_byte(mem, a, m); self.sbc(m); 8 }',
    '0xF3 => { let (a, c) = self.indirect_y(mem); let m = self.read_byte(mem, a).wrapping_add(1); self.write_byte(mem, a, m); self.sbc(m); 8 }'
)

# Illegal opcodes - SLO
code = code.replace(
    '0x1F => { let a = self.absolute_x(mem); let m = self.read_byte(mem, a); self.set_flag(Self::C, m & 0x80 != 0); let r = m << 1; self.write_byte(mem, a, r); self.a |= r; self.set_z_n(self.a); 7 }',
    '0x1F => { let (a, c) = self.absolute_x(mem); let m = self.read_byte(mem, a); self.set_flag(Self::C, m & 0x80 != 0); let r = m << 1; self.write_byte(mem, a, r); self.a |= r; self.set_z_n(self.a); 7 }'
)
code = code.replace(
    '0x1B => { let a = self.absolute_y(mem); let m = self.read_byte(mem, a); self.set_flag(Self::C, m & 0x80 != 0); let r = m << 1; self.write_byte(mem, a, r); self.a |= r; self.set_z_n(self.a); 7 }',
    '0x1B => { let (a, c) = self.absolute_y(mem); let m = self.read_byte(mem, a); self.set_flag(Self::C, m & 0x80 != 0); let r = m << 1; self.write_byte(mem, a, r); self.a |= r; self.set_z_n(self.a); 7 }'
)
code = code.replace(
    '0x13 => { let a = self.indirect_y(mem); let m = self.read_byte(mem, a); self.set_flag(Self::C, m & 0x80 != 0); let r = m << 1; self.write_byte(mem, a, r); self.a |= r; self.set_z_n(self.a); 8 }',
    '0x13 => { let (a, c) = self.indirect_y(mem); let m = self.read_byte(mem, a); self.set_flag(Self::C, m & 0x80 != 0); let r = m << 1; self.write_byte(mem, a, r); self.a |= r; self.set_z_n(self.a); 8 }'
)

# Illegal opcodes - RLA
code = code.replace(
    '0x3F => { let a = self.absolute_x(mem); let m = self.read_byte(mem, a); let c = self.get_flag(Self::C) as u8; self.set_flag(Self::C, m & 0x80 != 0); let r = (m << 1) | c; self.write_byte(mem, a, r); self.a &= r; self.set_z_n(self.a); 7 }',
    '0x3F => { let (a, c2) = self.absolute_x(mem); let m = self.read_byte(mem, a); let c = self.get_flag(Self::C) as u8; self.set_flag(Self::C, m & 0x80 != 0); let r = (m << 1) | c; self.write_byte(mem, a, r); self.a &= r; self.set_z_n(self.a); 7 }'
)
code = code.replace(
    '0x3B => { let a = self.absolute_y(mem); let m = self.read_byte(mem, a); let c = self.get_flag(Self::C) as u8; self.set_flag(Self::C, m & 0x80 != 0); let r = (m << 1) | c; self.write_byte(mem, a, r); self.a &= r; self.set_z_n(self.a); 7 }',
    '0x3B => { let (a, c2) = self.absolute_y(mem); let m = self.read_byte(mem, a); let c = self.get_flag(Self::C) as u8; self.set_flag(Self::C, m & 0x80 != 0); let r = (m << 1) | c; self.write_byte(mem, a, r); self.a &= r; self.set_z_n(self.a); 7 }'
)
code = code.replace(
    '0x33 => { let a = self.indirect_y(mem); let m = self.read_byte(mem, a); let c = self.get_flag(Self::C) as u8; self.set_flag(Self::C, m & 0x80 != 0); let r = (m << 1) | c; self.write_byte(mem, a, r); self.a &= r; self.set_z_n(self.a); 8 }',
    '0x33 => { let (a, c2) = self.indirect_y(mem); let m = self.read_byte(mem, a); let c = self.get_flag(Self::C) as u8; self.set_flag(Self::C, m & 0x80 != 0); let r = (m << 1) | c; self.write_byte(mem, a, r); self.a &= r; self.set_z_n(self.a); 8 }'
)

# Illegal opcodes - SRE
code = code.replace(
    '0x5F => { let a = self.absolute_x(mem); let m = self.read_byte(mem, a); self.set_flag(Self::C, m & 1 != 0); let r = m >> 1; self.write_byte(mem, a, r); self.a ^= r; self.set_z_n(self.a); 7 }',
    '0x5F => { let (a, c) = self.absolute_x(mem); let m = self.read_byte(mem, a); self.set_flag(Self::C, m & 1 != 0); let r = m >> 1; self.write_byte(mem, a, r); self.a ^= r; self.set_z_n(self.a); 7 }'
)
code = code.replace(
    '0x5B => { let a = self.absolute_y(mem); let m = self.read_byte(mem, a); self.set_flag(Self::C, m & 1 != 0); let r = m >> 1; self.write_byte(mem, a, r); self.a ^= r; self.set_z_n(self.a); 7 }',
    '0x5B => { let (a, c) = self.absolute_y(mem); let m = self.read_byte(mem, a); self.set_flag(Self::C, m & 1 != 0); let r = m >> 1; self.write_byte(mem, a, r); self.a ^= r; self.set_z_n(self.a); 7 }'
)
code = code.replace(
    '0x53 => { let a = self.indirect_y(mem); let m = self.read_byte(mem, a); self.set_flag(Self::C, m & 1 != 0); let r = m >> 1; self.write_byte(mem, a, r); self.a ^= r; self.set_z_n(self.a); 8 }',
    '0x53 => { let (a, c) = self.indirect_y(mem); let m = self.read_byte(mem, a); self.set_flag(Self::C, m & 1 != 0); let r = m >> 1; self.write_byte(mem, a, r); self.a ^= r; self.set_z_n(self.a); 8 }'
)

# Illegal opcodes - RRA
code = code.replace(
    '0x7F => { let a = self.absolute_x(mem); let m = self.read_byte(mem, a); let c = self.get_flag(Self::C) as u8; self.set_flag(Self::C, m & 1 != 0); let r = (m >> 1) | (c << 7); self.write_byte(mem, a, r); self.adc(r); 7 }',
    '0x7F => { let (a, c2) = self.absolute_x(mem); let m = self.read_byte(mem, a); let c = self.get_flag(Self::C) as u8; self.set_flag(Self::C, m & 1 != 0); let r = (m >> 1) | (c << 7); self.write_byte(mem, a, r); self.adc(r); 7 }'
)
code = code.replace(
    '0x7B => { let a = self.absolute_y(mem); let m = self.read_byte(mem, a); let c = self.get_flag(Self::C) as u8; self.set_flag(Self::C, m & 1 != 0); let r = (m >> 1) | (c << 7); self.write_byte(mem, a, r); self.adc(r); 7 }',
    '0x7B => { let (a, c2) = self.absolute_y(mem); let m = self.read_byte(mem, a); let c = self.get_flag(Self::C) as u8; self.set_flag(Self::C, m & 1 != 0); let r = (m >> 1) | (c << 7); self.write_byte(mem, a, r); self.adc(r); 7 }'
)
code = code.replace(
    '0x73 => { let a = self.indirect_y(mem); let m = self.read_byte(mem, a); let c = self.get_flag(Self::C) as u8; self.set_flag(Self::C, m & 1 != 0); let r = (m >> 1) | (c << 7); self.write_byte(mem, a, r); self.adc(r); 8 }',
    '0x73 => { let (a, c2) = self.indirect_y(mem); let m = self.read_byte(mem, a); let c = self.get_flag(Self::C) as u8; self.set_flag(Self::C, m & 1 != 0); let r = (m >> 1) | (c << 7); self.write_byte(mem, a, r); self.adc(r); 8 }'
)

# Illegal opcodes - SAX
code = code.replace(
    '0x93 => { let a = self.indirect_y(mem); self.write_byte(mem, a, self.a & self.x); 6 }',
    '0x93 => { let (a, c) = self.indirect_y(mem); self.write_byte(mem, a, self.a & self.x); 6 }'
)

with open('zae-a2600/src/cpu.rs', 'w') as f:
    f.write(code)

print("✅ تم تعديل cpu.rs بنجاح")