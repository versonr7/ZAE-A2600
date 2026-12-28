use zae_a2600::{cpu::Cpu, memory::Memory};

fn main() {
    let rom = include_bytes!("../../roms/Collect_NTSC.bin");
    let mut mem = Memory::new();
    mem.load_rom(rom);

    let mut cpu = Cpu::new();
    cpu.reset(&mut mem);

    // تشغيل 30 إطاراً حتى يستقر الرسم
    for _ in 0..30 {
        cpu.run_frame(&mut mem);
    }

    // طباعة حالة السطر 100
    let mut seen = false;
    for _ in 0..19912 {
        if mem.tia.wsync {
            let rem = 228 - mem.tia.cycle_in_scanline;
            mem.tia.tick_cycle(rem);
            mem.tick_riot(rem / 3);
            mem.tia.wsync = false;
        } else {
            let c = cpu.step_cycle(&mut mem) as u32;
            if c > 0 {
                mem.tia.tick_cycle(c * 3);
                mem.tick_riot(c);
            }
        }
        if mem.tia.scanline == 100 && !seen {
            seen = true;
            println!(
                "scanline=100 p0={} p1={} m0={} m1={} bl={} pf0={:02X} pf1={:02X} pf2={:02X} colubk={:02X} colupf={:02X} ctrlpf={:02X}",
                mem.tia.hpos_p0, mem.tia.hpos_p1,
                mem.tia.hpos_m0, mem.tia.hpos_m1, mem.tia.hpos_bl,
                mem.tia.pf0, mem.tia.pf1, mem.tia.pf2,
                mem.tia.colubk, mem.tia.colupf, mem.tia.ctrlpf
            );
        }
    }
}