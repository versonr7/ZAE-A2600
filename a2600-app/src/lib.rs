#![no_std]
#![allow(warnings)]

use core::ffi::{c_int, c_void};
use core::mem::MaybeUninit;
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, AtomicU32, AtomicU8, Ordering};

#[path = "../../../ZAVOGLES-GUI/za-app/src/glyphs_msdf.rs"]
mod glyphs_msdf;
use glyphs_msdf::FONT_GLYPHS;

use za_audio::{AudioOutput, UiSound, UiSynth};
use za_gles::font::BitmapFont;
use za_gles::{BackdropParams, BackdropRenderer, BatchRenderer, GlContext, RoundedRenderer, Texture};
use za_math::{Color, Mat4, Rect};
use za_sys::NativeWindow;
use za_xmb::{TouchAction, XmbState};
use zae_a2600::{cpu::Cpu, memory::Memory};

// ===== LOGGING =====
#[macro_export]
macro_rules! logfox {
    ($tag:expr, $msg:expr) => {
        {
            za_sys::android_log(za_sys::LogLevel::Info, $tag, $msg);
        }
    };
    ($tag:expr, $($arg:tt)*) => {
        {
            use core::fmt::Write;
            let mut buf = heapless::String::<256>::new();
            let _ = core::write!(buf, $($arg)*);
            za_sys::android_log(za_sys::LogLevel::Info, $tag, buf.as_str());
        }
    };
}

// ===== STATE =====
static RUNNING: AtomicBool = AtomicBool::new(false);
static WIDTH: AtomicI32 = AtomicI32::new(0);
static HEIGHT: AtomicI32 = AtomicI32::new(0);
// 0 = ZAVOGLES-GUI Menu, 1 = ZAE-A2600 Playing
static APP_MODE: AtomicU8 = AtomicU8::new(0);
static PENDING_IMPORT_ROM: AtomicBool = AtomicBool::new(false);
static XMB_STATE: XmbState = XmbState::new();
static mut UI_TIME_MS: u32 = 0;
static mut BACKDROP_STORAGE: MaybeUninit<BackdropRenderer> = MaybeUninit::uninit();
static BACKDROP: AtomicPtr<BackdropRenderer> = AtomicPtr::new(core::ptr::null_mut());
static mut ROUNDED_STORAGE: MaybeUninit<RoundedRenderer> = MaybeUninit::uninit();
static ROUNDED: AtomicPtr<RoundedRenderer> = AtomicPtr::new(core::ptr::null_mut());
static mut FONT_STORAGE: MaybeUninit<BitmapFont> = MaybeUninit::uninit();
static FONT: AtomicPtr<BitmapFont> = AtomicPtr::new(core::ptr::null_mut());
static FONT_ATLAS_BYTES: &[u8] = include_bytes!("../../../ZAVOGLES-GUI/assets/font_msdf.rgba");
const FONT_ATLAS_W: i32 = 1024;
const FONT_ATLAS_H: i32 = 1024;

// ===== EXTERNAL ROM LOADER (zero-alloc, lock-free) =====
const MAX_ROM_SIZE: usize = 65536;
static mut PENDING_ROM_BUF: [u8; MAX_ROM_SIZE] = [0; MAX_ROM_SIZE];
static PENDING_ROM_LEN: AtomicU32 = AtomicU32::new(0);

#[no_mangle]
pub extern "C" fn Java_com_versonr7_a2600app_A2600Activity_nativeRomBegin(
    _env: *mut c_void,
    _class: *mut c_void,
) {
    PENDING_ROM_LEN.store(0, Ordering::Release);
}

#[no_mangle]
pub extern "C" fn Java_com_versonr7_a2600app_A2600Activity_nativeRomWrite8(
    _env: *mut c_void,
    _class: *mut c_void,
    offset: i32,
    packed: i64,
    count: i32,
) {
    if offset < 0 || count <= 0 {
        return;
    }
    let off = offset as usize;
    let cnt = (count as usize).min(8);
    if off >= MAX_ROM_SIZE {
        return;
    }
    let bytes = (packed as u64).to_le_bytes();
    let end = (off + cnt).min(MAX_ROM_SIZE);
    unsafe {
        let len = end - off;
        PENDING_ROM_BUF[off..end].copy_from_slice(&bytes[..len]);
    }
}

#[no_mangle]
pub extern "C" fn Java_com_versonr7_a2600app_A2600Activity_nativeRomCommit(
    _env: *mut c_void,
    _class: *mut c_void,
    len: i32,
) {
    if len > 0 && (len as usize) <= MAX_ROM_SIZE {
        PENDING_ROM_LEN.store(len as u32, Ordering::Release);
    }
}
static INITIALIZED: AtomicBool = AtomicBool::new(false);
static FRAME_LOCK: AtomicBool = AtomicBool::new(false);
static NEED_MAKE_CURRENT: AtomicBool = AtomicBool::new(false);

struct FrameLockGuard;
impl FrameLockGuard {
    fn try_acquire() -> Option<Self> {
        if FRAME_LOCK
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Acquire)
            .is_ok()
        {
            Some(FrameLockGuard)
        } else {
            None
        }
    }
}
impl Drop for FrameLockGuard {
    fn drop(&mut self) {
        FRAME_LOCK.store(false, Ordering::Release);
    }
}

static mut GL_CTX_STORAGE: MaybeUninit<GlContext> = MaybeUninit::uninit();
static GL_CTX: AtomicPtr<GlContext> = AtomicPtr::new(core::ptr::null_mut());

static mut BATCH_STORAGE: MaybeUninit<BatchRenderer<2048, 3072>> = MaybeUninit::uninit();
static BATCH: AtomicPtr<BatchRenderer<2048, 3072>> = AtomicPtr::new(core::ptr::null_mut());

static JOY_UP: AtomicBool = AtomicBool::new(false);
static JOY_DOWN: AtomicBool = AtomicBool::new(false);
static JOY_LEFT: AtomicBool = AtomicBool::new(false);
static JOY_RIGHT: AtomicBool = AtomicBool::new(false);
static JOY_FIRE: AtomicBool = AtomicBool::new(false);
static JOY2_UP: AtomicBool = AtomicBool::new(false);
static JOY2_DOWN: AtomicBool = AtomicBool::new(false);
static JOY2_LEFT: AtomicBool = AtomicBool::new(false);
static JOY2_RIGHT: AtomicBool = AtomicBool::new(false);
static JOY2_FIRE: AtomicBool = AtomicBool::new(false);
static RESET_FRAMES: AtomicU32 = AtomicU32::new(0);
static SELECT_FRAMES: AtomicU32 = AtomicU32::new(0);

static mut SCREEN_TEX_STORAGE: MaybeUninit<Texture> = MaybeUninit::uninit();
static SCREEN_TEX: AtomicPtr<Texture> = AtomicPtr::new(core::ptr::null_mut());
static mut MEM_STORAGE: MaybeUninit<Memory> = MaybeUninit::uninit();
static mut CPU_STORAGE: MaybeUninit<Cpu> = MaybeUninit::uninit();
static EMU_INITIALIZED: AtomicBool = AtomicBool::new(false);
static mut AUDIO_STORAGE: MaybeUninit<AudioOutput> = MaybeUninit::uninit();
static AUDIO: AtomicPtr<AudioOutput> = AtomicPtr::new(core::ptr::null_mut());
static AUDIO_TRIED: AtomicBool = AtomicBool::new(false);

// Shared UI synth queue (0=none, 1=Startup, 2=Tick, 3=Select, 4=Confirm, 5=Toggle)
static PENDING_SOUND: AtomicU8 = AtomicU8::new(0);
static mut UI_SYNTH: UiSynth = UiSynth::new(44100.0);
static mut UI_AUDIO_BUF: [i16; 735] = [0; 735]; // ~16.6 ms at 44.1 kHz
static mut UI_AUDIO_POS: usize = 0;
static mut UI_AUDIO_LEN: usize = 0;

#[inline]
fn queue_ui_sound(code: u8) {
    PENDING_SOUND.store(code, Ordering::Release);
}

#[inline]
fn decode_ui_sound(code: u8) -> Option<UiSound> {
    match code {
        1 => Some(UiSound::Startup),
        2 => Some(UiSound::Tick),
        3 => Some(UiSound::Select),
        4 => Some(UiSound::Confirm),
        5 => Some(UiSound::Toggle),
        _ => None,
    }
}

#[no_mangle]
pub extern "C" fn Java_com_versonr7_a2600app_A2600Activity_nativeOnReset(
    _env: *mut c_void,
    _class: *mut c_void,
) {
    logfox!("A2600", "RESET pressed");
    RESET_FRAMES.store(30, Ordering::Release);
}

#[no_mangle]
pub extern "C" fn Java_com_versonr7_a2600app_A2600Activity_nativeOnSelect(
    _env: *mut c_void,
    _class: *mut c_void,
) {
    logfox!("A2600", "SELECT pressed");
    SELECT_FRAMES.store(20, Ordering::Release);
}

#[no_mangle]
pub extern "C" fn Java_com_versonr7_a2600app_A2600Activity_nativeOnJoystickP2(
    _env: *mut c_void,
    _class: *mut c_void,
    up: i32,
    down: i32,
    left: i32,
    right: i32,
    fire: i32,
) {
    JOY2_UP.store(up != 0, Ordering::Release);
    JOY2_DOWN.store(down != 0, Ordering::Release);
    JOY2_LEFT.store(left != 0, Ordering::Release);
    JOY2_RIGHT.store(right != 0, Ordering::Release);
    JOY2_FIRE.store(fire != 0, Ordering::Release);
}

#[no_mangle]
pub extern "C" fn Java_com_versonr7_a2600app_A2600Activity_nativeOnRenderThreadExit(
    _env: *mut c_void,
    _class: *mut c_void,
) {
    RUNNING.store(false, Ordering::Release);
    INITIALIZED.store(false, Ordering::Release);
    NEED_MAKE_CURRENT.store(false, Ordering::Release);

    let _guard = FrameLockGuard::try_acquire();

    unsafe {
        let ctx_ptr = GL_CTX.swap(core::ptr::null_mut(), Ordering::AcqRel);
        let has_current = if !ctx_ptr.is_null() {
            match (*ctx_ptr).make_current() {
                Ok(()) => true,
                Err(e) => {
                    logfox!("ZAVOGLES", "WARN: make_current failed on exit: {}", e);
                    false
                }
            }
        } else {
            false
        };

        if !FONT.swap(core::ptr::null_mut(), Ordering::AcqRel).is_null() && has_current {
            core::ptr::drop_in_place(FONT_STORAGE.as_mut_ptr());
        }
        if !SCREEN_TEX.swap(core::ptr::null_mut(), Ordering::AcqRel).is_null() && has_current {
            core::ptr::drop_in_place(SCREEN_TEX_STORAGE.as_mut_ptr());
        }
        if !BATCH.swap(core::ptr::null_mut(), Ordering::AcqRel).is_null() && has_current {
            core::ptr::drop_in_place(BATCH_STORAGE.as_mut_ptr());
        }
        if !ROUNDED.swap(core::ptr::null_mut(), Ordering::AcqRel).is_null() && has_current {
            core::ptr::drop_in_place(ROUNDED_STORAGE.as_mut_ptr());
        }
        if !BACKDROP.swap(core::ptr::null_mut(), Ordering::AcqRel).is_null() && has_current {
            core::ptr::drop_in_place(BACKDROP_STORAGE.as_mut_ptr());
        }

        if !AUDIO.swap(core::ptr::null_mut(), Ordering::AcqRel).is_null() {
            core::ptr::drop_in_place(AUDIO_STORAGE.as_mut_ptr());
        }
        AUDIO_TRIED.store(false, Ordering::Release);

        if !ctx_ptr.is_null() {
            core::ptr::drop_in_place(GL_CTX_STORAGE.as_mut_ptr());
        }
    }
}

#[no_mangle]
pub extern "C" fn Java_com_versonr7_a2600app_A2600Activity_nativeOnCreate(
    _env: *mut c_void,
    _class: *mut c_void,
) {
    logfox!("ZAVOGLES", "Native onCreate");
}

#[no_mangle]
pub extern "C" fn Java_com_versonr7_a2600app_A2600Activity_nativeOnSurfaceCreated(
    _env: *mut c_void,
    _class: *mut c_void,
    surface: *mut c_void,
) {
    logfox!("ZAVOGLES", "Native surfaceCreated");
    unsafe {
        let anw = za_sys::ANativeWindow_fromSurface(_env, surface);
        if anw.is_null() {
            return;
        }

        if let Some(win) = NativeWindow::from_raw(anw) {
            let w = win.width();
            let h = win.height();

            let ctx_ptr = GL_CTX.load(Ordering::Acquire);
            if ctx_ptr.is_null() {
                match GlContext::from_window(win) {
                    Ok(ctx) => {
                        GL_CTX_STORAGE.write(ctx);
                        GL_CTX.store(GL_CTX_STORAGE.as_mut_ptr(), Ordering::Release);
                        NEED_MAKE_CURRENT.store(true, Ordering::Release);
                        logfox!("ZAVOGLES", "EGL context created for the first time");
                    }
                    Err(e) => {
                        logfox!("ZAVOGLES", "ERROR: GlContext failed: {}", e);
                        return;
                    }
                }
            } else {
                let ctx = &mut *ctx_ptr;
                match ctx.update_surface(win) {
                    Ok(()) => {
                        NEED_MAKE_CURRENT.store(true, Ordering::Release);
                        logfox!("ZAVOGLES", "EGL surface updated successfully");
                    }
                    Err(e) => {
                        logfox!("ZAVOGLES", "ERROR: update_surface failed: {}", e);
                        return;
                    }
                }
            }

            WIDTH.store(w, Ordering::Release);
            HEIGHT.store(h, Ordering::Release);
            INITIALIZED.store(true, Ordering::Release);
            RUNNING.store(true, Ordering::Release);
        }
    }
}

#[no_mangle]
pub extern "C" fn Java_com_versonr7_a2600app_A2600Activity_nativeOnSurfaceChanged(
    _env: *mut c_void,
    _class: *mut c_void,
    width: i32,
    height: i32,
) {
    if width > 0 && height > 0 {
        WIDTH.store(width, Ordering::Release);
        HEIGHT.store(height, Ordering::Release);
    }
}

#[no_mangle]
pub extern "C" fn Java_com_versonr7_a2600app_A2600Activity_nativeOnSurfaceDestroyed(
    _env: *mut c_void,
    _class: *mut c_void,
) {
    RUNNING.store(false, Ordering::Release);
}

#[no_mangle]
pub extern "C" fn Java_com_versonr7_a2600app_A2600Activity_nativeOnPause(
    _env: *mut c_void,
    _class: *mut c_void,
) {
    RUNNING.store(false, Ordering::Release);
}

#[no_mangle]
pub extern "C" fn Java_com_versonr7_a2600app_A2600Activity_nativeOnResume(
    _env: *mut c_void,
    _class: *mut c_void,
) {
    if !GL_CTX.load(Ordering::Acquire).is_null() {
        RUNNING.store(true, Ordering::Release);
    }
}

#[no_mangle]
pub extern "C" fn Java_com_versonr7_a2600app_A2600Activity_nativeOnDestroy(
    _env: *mut c_void,
    _class: *mut c_void,
) {
    RUNNING.store(false, Ordering::Release);
}

#[no_mangle]
pub extern "C" fn Java_com_versonr7_a2600app_A2600Activity_nativeGetAppMode(
    _env: *mut c_void,
    _class: *mut c_void,
) -> i32 {
    APP_MODE.load(Ordering::Acquire) as i32
}

#[no_mangle]
pub extern "C" fn Java_com_versonr7_a2600app_A2600Activity_nativeGetFpsOverlay(
    _env: *mut c_void,
    _class: *mut c_void,
) -> i32 {
    if XMB_STATE.fps_overlay() { 1 } else { 0 }
}

#[no_mangle]
pub extern "C" fn Java_com_versonr7_a2600app_A2600Activity_nativeSetAppMode(
    _env: *mut c_void,
    _class: *mut c_void,
    mode: i32,
) {
    let next = if mode != 0 { 1 } else { 0 };
    let prev = APP_MODE.swap(next, Ordering::AcqRel);
    if prev != 0 && next == 0 {
        queue_ui_sound(3); // Back to menu sound
    }
}

#[no_mangle]
pub extern "C" fn Java_com_versonr7_a2600app_A2600Activity_nativeConsumeImportRom(
    _env: *mut c_void,
    _class: *mut c_void,
) -> i32 {
    if PENDING_IMPORT_ROM.swap(false, Ordering::AcqRel) { 1 } else { 0 }
}

#[no_mangle]
pub extern "C" fn Java_com_versonr7_a2600app_A2600Activity_nativeOnTouch(
    _env: *mut c_void,
    _class: *mut c_void,
    x: f32,
    y: f32,
    action: i32,
) {
    if action == 0 && APP_MODE.load(Ordering::Acquire) == 0 {
        let w = WIDTH.load(Ordering::Acquire) as f32;
        let h = HEIGHT.load(Ordering::Acquire) as f32;
        if w > 0.0 && h > 0.0 {
            match XMB_STATE.handle_touch_xy(x, y, w, h) {
                TouchAction::TabChanged(_) => {
                    queue_ui_sound(3); // Select
                }
                TouchAction::GameSelected(_) => {
                    queue_ui_sound(2); // Tick
                }
                TouchAction::PlayGame(_) => {
                    queue_ui_sound(4); // Confirm
                    APP_MODE.store(1, Ordering::Release);
                }
                TouchAction::ImportRom => {
                    queue_ui_sound(3); // Select
                    PENDING_IMPORT_ROM.store(true, Ordering::Release);
                }
                TouchAction::SettingChanged(_) => {
                    queue_ui_sound(5); // Toggle
                }
                TouchAction::None => {}
            }
        }
    }
}

#[no_mangle]
pub extern "C" fn Java_com_versonr7_a2600app_A2600Activity_nativeOnJoystick(
    _env: *mut c_void,
    _class: *mut c_void,
    up: i32,
    down: i32,
    left: i32,
    right: i32,
    fire: i32,
) {
    JOY_UP.store(up != 0, Ordering::Release);
    JOY_DOWN.store(down != 0, Ordering::Release);
    JOY_LEFT.store(left != 0, Ordering::Release);
    JOY_RIGHT.store(right != 0, Ordering::Release);
    JOY_FIRE.store(fire != 0, Ordering::Release);
}

#[no_mangle]
pub extern "C" fn Java_com_versonr7_a2600app_A2600Activity_nativeOnFrame(
    _env: *mut c_void,
    _class: *mut c_void,
) {
    let _guard = match FrameLockGuard::try_acquire() {
        Some(g) => g,
        None => return,
    };

    if !RUNNING.load(Ordering::Acquire) {
        return;
    }

    unsafe {
        let ctx_ptr = GL_CTX.load(Ordering::Acquire);
        if ctx_ptr.is_null() {
            return;
        }
        let ctx = &mut *ctx_ptr;

        if NEED_MAKE_CURRENT.swap(false, Ordering::AcqRel) {
            if let Err(e) = ctx.make_current() {
                logfox!("ZAVOGLES", "ERROR: make_current failed: {}", e);
                NEED_MAKE_CURRENT.store(true, Ordering::Release);
                return;
            }
            ctx.setup_gl_state();
        }

        let w_i32 = WIDTH.load(Ordering::Acquire);
        let h_i32 = HEIGHT.load(Ordering::Acquire);
        if w_i32 <= 0 || h_i32 <= 0 {
            return;
        }
        let w = w_i32 as f32;
        let h = h_i32 as f32;

        if BATCH.load(Ordering::Acquire).is_null() {
            match BatchRenderer::<2048, 3072>::new() {
                Ok(batch) => {
                    BATCH_STORAGE.write(batch);
                    BATCH.store(BATCH_STORAGE.as_mut_ptr(), Ordering::Release);
                }
                Err(e) => {
                    logfox!("ZAVOGLES", "ERROR: BatchRenderer failed: {}", e);
                    return;
                }
            }
        }

        if SCREEN_TEX.load(Ordering::Acquire).is_null() {
            match Texture::new() {
                Ok(tex) => {
                    SCREEN_TEX_STORAGE.write(tex);
                    SCREEN_TEX.store(SCREEN_TEX_STORAGE.as_mut_ptr(), Ordering::Release);
                }
                Err(e) => {
                    logfox!("ZAVOGLES", "ERROR: SCREEN_TEX failed: {}", e);
                }
            }
        }

        let batch = &mut *BATCH.load(Ordering::Acquire);

        ctx.update_viewport(w_i32, h_i32);
        ctx.clear();

        if APP_MODE.load(Ordering::Acquire) == 0 {
            let matrix = Mat4::ortho(0.0, w, h, 0.0, -1.0, 1.0);
            UI_TIME_MS = UI_TIME_MS.wrapping_add(16);
            let time = (UI_TIME_MS as f32) * 0.001;

            if BACKDROP.load(Ordering::Acquire).is_null() {
                if let Ok(b) = BackdropRenderer::new() {
                    BACKDROP_STORAGE.write(b);
                    BACKDROP.store(BACKDROP_STORAGE.as_mut_ptr(), Ordering::Release);
                }
            }
            let b_ptr = BACKDROP.load(Ordering::Acquire);
            if !b_ptr.is_null() {
                let backdrop = &*b_ptr;
                let params = BackdropParams {
                    theme: if XMB_STATE.is_oled() { 1.0 } else { 0.0 },
                    wave_amp: XMB_STATE.wave_amp(),
                    particle_density: XMB_STATE.particle_density(),
                    shake: 0.0,
                };
                backdrop.draw(w, h, time, &params);
            }

            if ROUNDED.load(Ordering::Acquire).is_null() {
                if let Ok(r) = RoundedRenderer::new() {
                    ROUNDED_STORAGE.write(r);
                    ROUNDED.store(ROUNDED_STORAGE.as_mut_ptr(), Ordering::Release);
                }
            }
            let r_ptr = ROUNDED.load(Ordering::Acquire);
            if !r_ptr.is_null() {
                let rounded = &*r_ptr;
                za_xmb::draw_xmb_rounded(rounded, &matrix, &XMB_STATE, w, h);
            }

            if FONT.load(Ordering::Acquire).is_null() {
                if let Ok(f) = BitmapFont::from_atlas_data(
                    FONT_ATLAS_BYTES,
                    FONT_ATLAS_W,
                    FONT_ATLAS_H,
                    FONT_GLYPHS,
                    60.0,
                ) {
                    FONT_STORAGE.write(f);
                    FONT.store(FONT_STORAGE.as_mut_ptr(), Ordering::Release);
                }
            }
            let f_ptr = FONT.load(Ordering::Acquire);
            if !f_ptr.is_null() {
                let font = &*f_ptr;
                batch.begin_frame();
                batch.is_msdf = true;
                za_xmb::draw_xmb_text(batch, &XMB_STATE, font, w, h);
                batch.end_frame(&matrix, time, 0.0, 0.0);
            }

            // --- Shared UI Audio (ZAVOGLES-GUI synth -> AAudio 44.1 kHz) ---
            if AUDIO.load(Ordering::Acquire).is_null() && !AUDIO_TRIED.swap(true, Ordering::AcqRel) {
                match AudioOutput::new(zae_a2600::tia::AUDIO_SAMPLE_RATE as i32) {
                    Ok(out) => {
                        AUDIO_STORAGE.write(out);
                        AUDIO.store(AUDIO_STORAGE.as_mut_ptr(), Ordering::Release);
                        UI_SYNTH.trigger(UiSound::Startup);
                        UI_AUDIO_POS = 0;
                        UI_AUDIO_LEN = 0;
                        logfox!("A2600", "AAudio started at 44100Hz (UI + TIA shared)");
                    }
                    Err(e) => {
                        logfox!("A2600", "ERROR: AAudio failed: {}", e);
                    }
                }
            }
            let audio_ptr = AUDIO.load(Ordering::Acquire);
            if !audio_ptr.is_null() {
                if let Some(snd) = decode_ui_sound(PENDING_SOUND.swap(0, Ordering::AcqRel)) {
                    UI_SYNTH.trigger(snd);
                }
                if UI_AUDIO_POS >= UI_AUDIO_LEN {
                    UI_SYNTH.fill_i16(&mut UI_AUDIO_BUF);
                    UI_AUDIO_POS = 0;
                    UI_AUDIO_LEN = UI_AUDIO_BUF.len();
                }
                let written = (*audio_ptr).write_i16(&UI_AUDIO_BUF[UI_AUDIO_POS..UI_AUDIO_LEN]);
                if written > 0 {
                    UI_AUDIO_POS += written as usize;
                }
            }

            if RUNNING.load(Ordering::Acquire) {
                if let Err(e) = ctx.swap_buffers() {
                    logfox!("ZAVOGLES", "ERROR: swap_buffers: {}", e);
                }
            }
            return;
        }

        #[inline(never)]
        unsafe fn init_emu_with_rom(rom: &[u8]) {
            let mut mem = Memory::new();
            mem.load_rom(rom);
            MEM_STORAGE.write(mem);

            let mut cpu = Cpu::new();
            cpu.reset(&mut *MEM_STORAGE.as_mut_ptr());
            CPU_STORAGE.write(cpu);
            EMU_INITIALIZED.store(true, Ordering::Release);
        }

        let pending_len = PENDING_ROM_LEN.swap(0, Ordering::AcqRel) as usize;
        if pending_len > 0 && pending_len <= MAX_ROM_SIZE {
            init_emu_with_rom(&PENDING_ROM_BUF[..pending_len]);
            logfox!("A2600", "Loaded external ROM: {} bytes", pending_len);
        } else if !EMU_INITIALIZED.load(Ordering::Acquire) {
            let rom = include_bytes!("../../roms/Collect_NTSC.bin");
            init_emu_with_rom(rom);
        }

        {
            let mem = &mut *MEM_STORAGE.as_mut_ptr();
            mem.set_joystick(
                JOY_UP.load(Ordering::Acquire),
                JOY_DOWN.load(Ordering::Acquire),
                JOY_LEFT.load(Ordering::Acquire),
                JOY_RIGHT.load(Ordering::Acquire),
            );
            mem.set_fire(JOY_FIRE.load(Ordering::Acquire));

            mem.set_joystick_p2(
                JOY2_UP.load(Ordering::Acquire),
                JOY2_DOWN.load(Ordering::Acquire),
                JOY2_LEFT.load(Ordering::Acquire),
                JOY2_RIGHT.load(Ordering::Acquire),
            );
            mem.set_fire_p2(JOY2_FIRE.load(Ordering::Acquire));

            let cnt = RESET_FRAMES.load(Ordering::Acquire);
            if cnt > 0 {
                mem.set_reset(true);
                RESET_FRAMES.store(cnt - 1, Ordering::Release);
            } else {
                mem.set_reset(false);
            }

            let sel = SELECT_FRAMES.load(Ordering::Acquire);
            if sel > 0 {
                mem.set_select(true);
                SELECT_FRAMES.store(sel - 1, Ordering::Release);
            } else {
                mem.set_select(false);
            }
        }

        // --- ⚠️ [Cycle-Accurate] تشغيل إطار واحد (19912 دورة CPU) ---
        let mem = &mut *MEM_STORAGE.as_mut_ptr();
        let cpu = &mut *CPU_STORAGE.as_mut_ptr();
                cpu.run_for_cycles(mem, 19912);

        if AUDIO.load(Ordering::Acquire).is_null() && !AUDIO_TRIED.swap(true, Ordering::AcqRel) {
            match AudioOutput::new(zae_a2600::tia::AUDIO_SAMPLE_RATE as i32) {
                Ok(out) => {
                    AUDIO_STORAGE.write(out);
                    AUDIO.store(AUDIO_STORAGE.as_mut_ptr(), Ordering::Release);
                    logfox!("A2600", "AAudio started at 44100Hz");
                }
                Err(e) => {
                    logfox!("A2600", "ERROR: AAudio failed: {}", e);
                }
            }
        }

        let audio_ptr = AUDIO.load(Ordering::Acquire);
        if !audio_ptr.is_null() {
            let mut pcm = [0i16; 1024];
            let mut count = 0;
            while count < pcm.len() && mem.tia.audio_available() > 0 {
                pcm[count] = mem.tia.pop_audio_sample();
                count += 1;
            }
            if count > 0 {
                (*audio_ptr).write_i16(&pcm[..count]);
            }
        }

        let tex_ptr = SCREEN_TEX.load(Ordering::Acquire);
        if !tex_ptr.is_null() {
            let tex = &*tex_ptr;
            let _ = tex.upload_rgba(
                zae_a2600::tia::FB_WIDTH as i32,
                zae_a2600::tia::FB_HEIGHT as i32,
                &mem.tia.framebuffer,
            );
            tex.set_filter_nearest(true);
            batch.begin_frame();
            batch.is_msdf = false; // ✅ هذه صورة لعبة وليست نص
            batch.set_texture(tex);
            batch.draw_quad(
                Rect::from_coords(0.0, 0.0, w, h),
                Rect::from_coords(0.0, 0.0, 1.0, 1.0),
                Color::WHITE,
            );
            batch.end_frame(&Mat4::ortho(0.0, w, h, 0.0, -1.0, 1.0), 0.0, 0.0, 0.0);
        }

        if RUNNING.load(Ordering::Acquire) {
            if let Err(e) = ctx.swap_buffers() {
                logfox!("ZAVOGLES", "ERROR: swap_buffers: {}", e);
            }
        }
    }
}

#[cfg(not(test))]
#[no_mangle]
pub extern "C" fn rust_eh_personality() {}

#[cfg(not(test))]
#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    za_sys::android_log(za_sys::LogLevel::Error, "ZAVOGLES", "PANIC!");
    unsafe { libc::abort() }
}
