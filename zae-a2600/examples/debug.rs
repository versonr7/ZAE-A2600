use zae_a2600::{cpu::Cpu, memory::Memory};

fn main() {
    let rom = include_bytes!("../../roms/adventure.bin");
    let mut mem = Memory::new();
    mem.load_rom(rom);

    let mut cpu = Cpu::new();
    cpu.reset(&mut mem);

    println!("PC after reset: 0x{:04X}", cpu.pc);
    println!("=== Monitoring all TIA writes (first 5 frames) ===");

    mem.trace_fn = Some(|reg, val, sl, cyc| {
        if reg < 0x40 {
            println!("[TIA W] sl={} cyc={} reg=0x{:02X} val=0x{:02X}", sl, cyc, reg, val);
        }
    });

    let mut total_cpu_cycles = 0u32;
    let mut frame = 0;

    while frame < 5 {
        if frame < 3 {
            mem.set_joystick(false, false, false, true); // right
        } else {
            mem.set_joystick(false, false, false, false);
        }

        if mem.tia.wsync {
            let remaining_tia = 228 - mem.tia.cycle_in_scanline;
            mem.tia.tick_cycle(remaining_tia);
            mem.tick_riot(remaining_tia / 3);
            mem.tia.wsync = false;
        } else {
            let cpu_cycles = cpu.step_cycle(&mut mem) as u32;
            if cpu_cycles > 0 {
                mem.tia.tick_cycle(cpu_cycles * 3);
                mem.tick_riot(cpu_cycles);
                total_cpu_cycles += cpu_cycles;
            }
        }

        if total_cpu_cycles >= 19912 {
            frame += 1;
            total_cpu_cycles = 0;
            println!("[F{}] hpos_p0={}", frame, mem.tia.hpos_p0);
        }
    }

    println!("=== Done ===");
}