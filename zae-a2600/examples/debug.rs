use zae_a2600::{cpu::Cpu, memory::Memory, tia::{FB_HEIGHT, FB_WIDTH}};

fn main() {
    let rom = include_bytes!("../../roms/Collect_NTSC.bin");
    let mut mem = Memory::new();
    mem.load_rom(rom);

    let mut cpu = Cpu::new();
    cpu.reset(&mut mem);

    for _ in 0..45 {
        cpu.run_frame(&mut mem);
    }

    let c0 = {
        let i = (180 * FB_WIDTH + 20) * 4;
        (mem.tia.framebuffer[i], mem.tia.framebuffer[i+1], mem.tia.framebuffer[i+2])
    };
    println!("bg@row180,x20 = {:?}, FB={}x{}", c0, FB_WIDTH, FB_HEIGHT);
    for row in 150..FB_HEIGHT {
        let mut s = String::new();
        let mut diff = 0;
        for x in 48..112 {
            let i = (row * FB_WIDTH + x) * 4;
            let c = (mem.tia.framebuffer[i], mem.tia.framebuffer[i+1], mem.tia.framebuffer[i+2]);
            if c == c0 { s.push('.'); } else { s.push('#'); diff += 1; }
        }
        if diff > 0 {
            println!("{:3}: {}", row, s);
        }
    }
}
