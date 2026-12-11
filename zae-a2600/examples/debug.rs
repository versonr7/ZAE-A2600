use zae_a2600::{cpu::Cpu, memory::Memory};

fn main() {
    let rom = include_bytes!("../../roms/Collect_NTSC.bin");
    let mut mem = Memory::new();
    mem.load_rom(rom);

    let mut cpu = Cpu::new();
    cpu.reset(&mut mem);

    println!("PC after reset: 0x{:04X}", cpu.pc);
    println!("=== Testing collision with simulated input ===");

    let mut total_cpu_cycles = 0u32;
    let mut frame = 0;

    while frame < 100 {
        if frame < 50 {
            mem.set_joystick(false, false, true, false);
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

            let any_coll = mem.tia.cxm0p | mem.tia.cxm1p | mem.tia.cxp0fb
                | mem.tia.cxp1fb | mem.tia.cxm0fb | mem.tia.cxm1fb
                | mem.tia.cxblpf | mem.tia.cxppmm;
            
            if any_coll != 0 {
                // ✅ أضفنا PF2
                println!("[F{}] COLLISION! hpos_p0={} PF0={:02X} PF1={:02X} PF2={:02X}", 
                    frame, mem.tia.hpos_p0, mem.tia.pf0, mem.tia.pf1, mem.tia.pf2);
            }

            if frame % 10 == 0 {
                println!("[F{}] hpos_p0={} PF0={:02X} PF1={:02X} PF2={:02X} coll={:02X}", 
                    frame, mem.tia.hpos_p0, mem.tia.pf0, mem.tia.pf1, mem.tia.pf2, any_coll);
            }
        }
    }

    println!("=== Done ===");
}