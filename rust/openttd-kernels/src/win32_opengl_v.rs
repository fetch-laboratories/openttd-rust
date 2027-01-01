/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! OpenGL backend of the Windows video driver (`video/win32_v.h`, `video/win32_v.cpp`).
//!
//! # Contract
//!
//! All WGL context and [`crate::opengl`] calls run on the main thread under the contract of
//! [`crate::win32_v`], [`crate::opengl`], and [`crate::video_driver`]. `dc`, `gl_rc`, and
//! `context_thread` are atomic so any-thread fatal-error `Stop` checks context ownership without a
//! data race and skips [`crate::opengl`]/WGL teardown when invoked off the context-owning thread.

use crate::blitter::{PaletteAnimation, current_blitter};
use crate::debug::{debug, level};
use crate::driver::{DriverFactory, cur_resolution, get_driver_param_bool, set_cur_resolution};
use crate::framerate_type::PerformanceMeasurer;
use crate::game_state::GameState;
use crate::geometry_type::Rect;
use crate::gfx_func::screen::{
    fullscreen, mark_whole_screen_dirty, screen_address, screen_dst_ptr, screen_size,
};
use crate::opengl;
use crate::raw_field::write_field;
use crate::services_assert::native_assert;
use crate::session::{Outcome, Session};
use crate::video_driver::{GuiTick, VideoDriver, video_vsync};
use crate::win32_v::{
    Win32Backend, Win32VideoState, WndProcTarget, try_create_wgl_context, with_local_palette,
    with_local_palette_ref,
};
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::ffi::{CStr, c_char, c_int, c_void};
use std::mem::MaybeUninit;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicPtr, AtomicU32, Ordering};
use windows_sys::Win32::Foundation::{FARPROC, HWND, PROC};
use windows_sys::Win32::Graphics::Gdi::{GetDC, HDC, ReleaseDC};
use windows_sys::Win32::Graphics::OpenGL::{
    ChoosePixelFormat, HGLRC, PFD_DEPTH_DONTCARE, PFD_DOUBLEBUFFER, PFD_DRAW_TO_WINDOW,
    PFD_MAIN_PLANE, PFD_SUPPORT_COMPOSITION, PFD_SUPPORT_OPENGL, PFD_TYPE_RGBA,
    PIXELFORMATDESCRIPTOR, SetPixelFormat, SwapBuffers, wglCreateContext, wglDeleteContext,
    wglGetProcAddress, wglMakeCurrent,
};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, WS_OVERLAPPEDWINDOW,
};
use windows_sys::core::BOOL;
use windows_sys::w;

/// `PFNWGLCREATECONTEXTATTRIBSARBPROC`.
type PfnWglCreateContextAttribsArb =
    unsafe extern "system" fn(hdc: HDC, share_context: HGLRC, attrib_list: *const c_int) -> HGLRC;
/// `PFNWGLGETEXTENSIONSSTRINGARBPROC`.
type PfnWglGetExtensionsStringArb = unsafe extern "system" fn(hdc: HDC) -> *const c_char;
/// `PFNWGLSWAPINTERVALEXTPROC`.
type PfnWglSwapIntervalExt = unsafe extern "system" fn(interval: c_int) -> BOOL;

/// `_wglCreateContextAttribsARB`.
static WGL_CREATE_CONTEXT_ATTRIBS_ARB: GameState<Cell<Option<PfnWglCreateContextAttribsArb>>> =
    GameState::new(Cell::new(None));
/// `_wglSwapIntervalEXT`.
static WGL_SWAP_INTERVAL_EXT: GameState<Cell<Option<PfnWglSwapIntervalExt>>> =
    GameState::new(Cell::new(None));
/// `_hasWGLARBCreateContextProfile`: is `WGL_ARB_create_context_profile` supported?
static HAS_WGL_ARB_CREATE_CONTEXT_PROFILE: GameState<Cell<bool>> = GameState::new(Cell::new(false));

/// `VideoDriver_Win32OpenGL`: the OpenGL video driver for Windows.
struct VideoDriverWin32OpenGl;

/// Static thin-pointer slot for publishing the active driver atomically.
static DRIVER: &dyn VideoDriver = &VideoDriverWin32OpenGl;

/// Base state of `VideoDriver_Win32OpenGL`.
static STATE: GameState<Win32VideoState> = GameState::new(Win32VideoState::new(true));

/// Dispatch descriptor stored in `GWLP_USERDATA` for `VideoDriver_Win32OpenGL`.
static OPENGL_TARGET: WndProcTarget = WndProcTarget {
    state,
    backend: &VideoDriverWin32OpenGl,
};

/// OpenGL-specific state of `VideoDriver_Win32OpenGL`.
struct GlState {
    /// Window device context (`dc`), atomic for any-thread fatal-error `Stop`.
    dc: AtomicPtr<c_void>,
    /// OpenGL context (`gl_rc`), atomic for any-thread fatal-error `Stop`.
    gl_rc: AtomicPtr<c_void>,
    /// Win32 thread ID that owns the current WGL context and [`crate::opengl`] singleton (`0` when
    /// none is active). Checked in [`VideoDriverWin32OpenGl::destroy_context`] so off-thread fatal
    /// `Stop` never races with main-thread painting or calls `wglDeleteContext` from a non-owner.
    context_thread: AtomicU32,
    /// Animation buffer from OpenGL back-end (`anim_buffer`).
    anim_buffer: Cell<*mut u8>,
    /// Information string about selected driver (`driver_info`).
    driver_info: RefCell<Vec<u8>>,
}

static GL: GameState<GlState> = GameState::new(GlState {
    dc: AtomicPtr::new(null_mut()),
    gl_rc: AtomicPtr::new(null_mut()),
    context_thread: AtomicU32::new(0),
    anim_buffer: Cell::new(null_mut()),
    driver_info: RefCell::new(Vec::new()),
});

/// `FVideoDriver_Win32OpenGL`: the factory for Windows' OpenGL video driver.
pub(crate) const fn factory() -> DriverFactory {
    crate::video_driver::factory(
        10,
        "win32-opengl",
        "Win32 OpenGL Video Driver",
        &DRIVER,
        true,
    )
}

/// Borrow [`STATE`].
#[expect(unsafe_code, reason = "borrows the driver's main-thread state")]
fn state() -> &'static Win32VideoState {
    // SAFETY: The module's contract.
    unsafe { &*STATE.get() }
}

/// Borrow [`GL`].
#[expect(unsafe_code, reason = "borrows the driver's OpenGL state")]
fn gl() -> &'static GlState {
    // SAFETY: Main-thread calls access `anim_buffer` and `driver_info` under the module contract;
    // any-thread fatal-error `Stop` accesses only the atomic `context_thread`, `gl_rc`, and `dc`
    // fields.
    unsafe { &*GL.get() }
}

/// Platform-specific callback to get an OpenGL function pointer (`GetOGLProcAddressCallback`).
#[expect(
    unsafe_code,
    reason = "resolves OpenGL symbols via wglGetProcAddress or opengl32.dll and converts to OGLProc"
)]
extern "C" fn get_ogl_proc_address_callback(proc: *const c_char) -> opengl::OGLProc {
    // SAFETY: `proc` is a NUL-terminated OpenGL function name; WGL/GetProcAddress return either
    // None or a valid function pointer.
    unsafe {
        let mut ret: PROC = wglGetProcAddress(proc.cast());
        if ret.is_none() {
            // Non-extension GL function? Try normal loading.
            let module = GetModuleHandleW(w!("opengl32"));
            let far: FARPROC = GetProcAddress(module, proc.cast());
            ret = far;
        }
        std::mem::transmute::<PROC, opengl::OGLProc>(ret)
    }
}

/// Construct the `PIXELFORMATDESCRIPTOR` requested for OpenGL windows.
#[expect(
    clippy::cast_possible_truncation,
    reason = "sizeof(PIXELFORMATDESCRIPTOR) is 40, fits in u16"
)]
fn opengl_pixel_format_descriptor() -> PIXELFORMATDESCRIPTOR {
    let mut pfd = PIXELFORMATDESCRIPTOR {
        nSize: size_of::<PIXELFORMATDESCRIPTOR>() as u16, // Size of this struct.
        nVersion: 1,                                      // Version of this struct.
        dwFlags: PFD_DRAW_TO_WINDOW                       // Require window support.
            | PFD_SUPPORT_OPENGL                          // Require OpenGL support.
            | PFD_DOUBLEBUFFER                            // Use double buffering.
            | PFD_DEPTH_DONTCARE,
        iPixelType: PFD_TYPE_RGBA, // Request RGBA format.
        cColorBits: 24,            // 24 bpp (excluding alpha).
        // Colour bits and shift ignored.
        cRedBits: 0,
        cRedShift: 0,
        cGreenBits: 0,
        cGreenShift: 0,
        cBlueBits: 0,
        cBlueShift: 0,
        cAlphaBits: 0,
        cAlphaShift: 0,
        // No accumulation buffer.
        cAccumBits: 0,
        cAccumRedBits: 0,
        cAccumGreenBits: 0,
        cAccumBlueBits: 0,
        cAccumAlphaBits: 0,
        // No depth/stencil buffer.
        cDepthBits: 0,
        cStencilBits: 0,
        // No aux buffers.
        cAuxBuffers: 0,
        iLayerType: PFD_MAIN_PLANE as u8, // Main layer.
        // Ignored/reserved.
        bReserved: 0,
        dwLayerMask: 0,
        dwVisibleMask: 0,
        dwDamageMask: 0,
    };

    pfd.dwFlags |= PFD_SUPPORT_COMPOSITION; // Make OpenTTD compatible with Aero.
    pfd
}

/// `SelectPixelFormat`: set the pixel format of a window.
#[expect(unsafe_code, reason = "calls ChoosePixelFormat and SetPixelFormat")]
fn select_pixel_format(dc: HDC) -> Result<(), &'static str> {
    // Request a 24 bpp double-buffered RGBA OpenGL window pixel format with no
    // accumulation, depth/stencil, or auxiliary buffers, and Aero composition enabled.
    let pfd = opengl_pixel_format_descriptor();

    // Choose a suitable pixel format.
    // SAFETY: `dc` is a live window DC and `pfd` is initialized.
    let format = unsafe { ChoosePixelFormat(dc, &raw const pfd) };
    if format == 0 {
        return Err("No suitable pixel format found");
    }
    // SAFETY: `format` was returned by `ChoosePixelFormat` for `dc` and `pfd`.
    if unsafe { SetPixelFormat(dc, format, &raw const pfd) } == 0 {
        return Err("Can't set pixel format");
    }

    Ok(())
}

/// `LoadWGLExtensions`: bind all WGL extension functions we need.
#[expect(
    unsafe_code,
    reason = "creates a dummy Win32 window and WGL context to query WGL extension functions"
)]
fn load_wgl_extensions() {
    // Querying the supported WGL extensions and loading the matching
    // functions requires a valid context, even for the extensions
    // regarding context creation. To get around this, we create
    // a dummy window with a dummy context. The extension functions
    // remain valid even after this context is destroyed.
    // SAFETY: `"STATIC"` and `"dummy"` are static NUL-terminated UTF-16 strings.
    let wnd = unsafe {
        CreateWindowExW(
            0,
            w!("STATIC"),
            w!("dummy"),
            WS_OVERLAPPEDWINDOW,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        )
    };
    // SAFETY: `wnd` is a Win32 window handle (or null, handled by `GetDC`).
    let dc = unsafe { GetDC(wnd) };

    // Set pixel format of the window.
    if select_pixel_format(dc).is_ok() {
        // Create rendering context.
        // SAFETY: `dc` has a valid OpenGL pixel format.
        let rc = unsafe { wglCreateContext(dc) };
        if !rc.is_null() {
            // SAFETY: `dc` and `rc` are live.
            unsafe { wglMakeCurrent(dc, rc) };

            // Get list of WGL extensions.
            // SAFETY: Active WGL context on main thread; function pointer transmutes match WGL specs.
            unsafe {
                let get_exts: Option<PfnWglGetExtensionsStringArb> =
                    std::mem::transmute::<PROC, Option<PfnWglGetExtensionsStringArb>>(
                        wglGetProcAddress(c"wglGetExtensionsStringARB".as_ptr().cast()),
                    );
                if let Some(wgl_get_extensions_string_arb) = get_exts {
                    let exts_ptr = wgl_get_extensions_string_arb(dc);
                    if !exts_ptr.is_null() {
                        let wgl_exts = CStr::from_ptr(exts_ptr).to_bytes();
                        // Bind supported functions.
                        if opengl::has_string_in_extension_list(wgl_exts, b"WGL_ARB_create_context")
                        {
                            let proc = std::mem::transmute::<
                                PROC,
                                Option<PfnWglCreateContextAttribsArb>,
                            >(wglGetProcAddress(
                                c"wglCreateContextAttribsARB".as_ptr().cast(),
                            ));
                            (&*WGL_CREATE_CONTEXT_ATTRIBS_ARB.get()).set(proc);
                        }
                        (&*HAS_WGL_ARB_CREATE_CONTEXT_PROFILE.get()).set(
                            opengl::has_string_in_extension_list(
                                wgl_exts,
                                b"WGL_ARB_create_context_profile",
                            ),
                        );
                        if opengl::has_string_in_extension_list(wgl_exts, b"WGL_EXT_swap_control") {
                            let proc = std::mem::transmute::<PROC, Option<PfnWglSwapIntervalExt>>(
                                wglGetProcAddress(c"wglSwapIntervalEXT".as_ptr().cast()),
                            );
                            (&*WGL_SWAP_INTERVAL_EXT.get()).set(proc);
                        }
                    }
                }

                wglMakeCurrent(null_mut(), null_mut());
                wglDeleteContext(rc);
            }
        }
    }

    // SAFETY: Tears down dummy DC and window.
    unsafe {
        ReleaseDC(wnd, dc);
        DestroyWindow(wnd);
    }
}

impl VideoDriverWin32OpenGl {
    /// `VideoDriver_Win32OpenGL::AllocateContext`.
    #[expect(unsafe_code, reason = "creates and activates a WGL OpenGL context")]
    fn allocate_context(&self) -> Result<(), &'static str> {
        // SAFETY: `GetCurrentThreadId` has no preconditions; records the context-owning thread
        // before acquiring `dc`, creating `gl_rc`, or initializing `opengl::INSTANCE`.
        gl().context_thread
            .store(unsafe { GetCurrentThreadId() }, Ordering::Relaxed);
        // SAFETY: `main_wnd` is live on the main thread.
        let dc = unsafe { GetDC(state().main_wnd.load(Ordering::Relaxed)) };
        gl().dc.store(dc, Ordering::Relaxed);

        select_pixel_format(dc)?;

        let mut rc: HGLRC = null_mut();

        // Create OpenGL device context. Try to get an 3.2+ context if possible.
        // SAFETY: The module's contract: main thread only.
        let create_attribs = unsafe { &*WGL_CREATE_CONTEXT_ATTRIBS_ARB.get() }.get();
        if let Some(wgl_create_context_attribs_arb) = create_attribs {
            // SAFETY: The module's contract: main thread only.
            let has_profile = unsafe { &*HAS_WGL_ARB_CREATE_CONTEXT_PROFILE.get() }.get();
            let debug_level = level(|l| l.driver);
            if let Some(created) = try_create_wgl_context(debug_level, has_profile, |attribs| {
                // SAFETY: `dc` has a valid pixel format and `attribs` is 0-terminated.
                let ctx =
                    unsafe { wgl_create_context_attribs_arb(dc, null_mut(), attribs.as_ptr()) };
                (!ctx.is_null()).then_some(ctx)
            }) {
                rc = created;
            }
        }

        if rc.is_null() {
            // Old OpenGL or old driver, let's hope for the best.
            // SAFETY: `dc` has a valid pixel format.
            rc = unsafe { wglCreateContext(dc) };
            if rc.is_null() {
                return Err("Can't create OpenGL context");
            }
        }
        // SAFETY: `dc` and `rc` are live.
        if unsafe { wglMakeCurrent(dc, rc) } == 0 {
            return Err("Can't activate GL context");
        }

        self.toggle_vsync(video_vsync());

        gl().gl_rc.store(rc, Ordering::Relaxed);
        opengl::create(
            get_ogl_proc_address_callback,
            Win32VideoState::get_screen_size(),
        )
    }

    /// `VideoDriver_Win32OpenGL::DestroyContext`: tears down [`crate::opengl`] and the WGL context
    /// on the thread that created them. When no context is owned by the calling thread (including
    /// off-thread fatal `Stop` from a worker thread), returns without touching [`crate::opengl`]
    /// or WGL so it cannot race with main-thread painting or detach another thread's context.
    #[expect(unsafe_code, reason = "destroys the WGL context and releases the DC")]
    fn destroy_context() {
        // SAFETY: `GetCurrentThreadId` has no preconditions (Windows thread IDs are non-zero).
        let current = unsafe { GetCurrentThreadId() };
        if gl().context_thread.load(Ordering::Relaxed) != current {
            return;
        }

        opengl::destroy();

        // SAFETY: Detaches any current context on the context-owning thread.
        unsafe { wglMakeCurrent(null_mut(), null_mut()) };
        let rc = gl().gl_rc.swap(null_mut(), Ordering::Relaxed);
        if !rc.is_null() {
            // SAFETY: `rc` was created by `wglCreateContext*` on this thread and is no longer current.
            unsafe { wglDeleteContext(rc) };
        }
        let dc = gl().dc.swap(null_mut(), Ordering::Relaxed);
        if !dc.is_null() {
            // SAFETY: `dc` was acquired from `GetDC(main_wnd)`.
            unsafe { ReleaseDC(state().main_wnd.load(Ordering::Relaxed), dc) };
        }
        gl().context_thread.store(0, Ordering::Relaxed);
    }
}

impl Win32Backend for VideoDriverWin32OpenGl {
    fn get_fullscreen_bpp(&self) -> u8 {
        32 // OpenGL is always 32 bpp.
    }

    #[expect(
        unsafe_code,
        reason = "swaps OpenGL buffers and updates `_screen.dst_ptr`"
    )]
    fn allocate_backing_store(&self, w: i32, h: i32, force: bool) -> bool {
        if !force && screen_size() == (w, h) {
            return false;
        }

        let w = w.max(64);
        let h = h.max(64);
        state().width.set(w);
        state().height.set(h);

        if gl().gl_rc.load(Ordering::Relaxed).is_null() {
            return false;
        }

        if !screen_dst_ptr().is_null() {
            self.release_video_pointer();
        }

        state().dirty_rect.set(Rect::default());
        let res = opengl::resize(w, h, force);
        // SAFETY: `dc` has the active OpenGL context on the main thread.
        unsafe { SwapBuffers(gl().dc.load(Ordering::Relaxed)) };
        write_field!(screen_address(), dst_ptr, self.get_video_pointer());

        res
    }

    fn get_video_pointer(&self) -> *mut c_void {
        if current_blitter().needs_animation_buffer() {
            gl().anim_buffer.set(opengl::get_anim_buffer().cast());
        }
        opengl::get_video_buffer()
    }

    #[expect(
        unsafe_code,
        reason = "clears `_screen.dst_ptr` after releasing GL buffers"
    )]
    fn release_video_pointer(&self) {
        let dirty = state().dirty_rect.get();
        if !gl().anim_buffer.get().is_null() {
            opengl::release_anim_buffer(&dirty);
        }
        opengl::release_video_buffer(&dirty);
        state().dirty_rect.set(Rect::default());
        write_field!(screen_address(), dst_ptr, null_mut());
        gl().anim_buffer.set(null_mut());
    }

    fn palette_changed(&self, _hwnd: HWND) {}

    fn wnd_proc_target(&self) -> &'static WndProcTarget {
        &OPENGL_TARGET
    }
}

impl GuiTick for VideoDriverWin32OpenGl {
    fn lock_video_buffer(&self) -> bool {
        state().lock_video_buffer(self)
    }

    fn poll_event(&self) -> bool {
        Win32VideoState::poll_event()
    }

    fn input_loop(&self) {
        state().input_loop();
    }

    fn populate_system_sprites(&self) {
        opengl::populate_cursor_cache();
    }

    fn check_palette_anim(&self) {
        state().check_palette_anim();
    }

    #[expect(
        unsafe_code,
        reason = "records PFE_VIDEO measurement and swaps OpenGL buffers"
    )]
    fn paint(&self) {
        let mut measurer_storage = MaybeUninit::uninit();
        // SAFETY: Running on the main thread; when `is_game_threaded` is true, `new_video` defers
        // publication to the next draw tick under the game-state mutex.
        let _framerate = unsafe {
            PerformanceMeasurer::new_video(
                &mut measurer_storage,
                state().base().is_game_threaded.get(),
            )
        };

        let count_dirty = with_local_palette_ref(|local| local.count_dirty);
        if count_dirty != 0 {
            let blitter = current_blitter();
            // End the `LOCAL_PALETTE` borrow before OpenGL and blitter dispatch.
            let local = with_local_palette_ref(Clone::clone);
            let first = local.first_dirty.cast_unsigned();
            let count = local.count_dirty.cast_unsigned();

            // Always push a changed palette to OpenGL.
            opengl::update_palette(
                &local.palette[first as usize..(first + count) as usize],
                first,
            );
            if blitter.use_palette_animation() == PaletteAnimation::Blitter {
                blitter.palette_animate(&local);
            }

            with_local_palette(|local| local.count_dirty = 0);
        }

        opengl::paint();
        opengl::draw_mouse_cursor();

        // SAFETY: `dc` has the active OpenGL context on the main thread.
        unsafe { SwapBuffers(gl().dc.load(Ordering::Relaxed)) };
    }

    fn unlock_video_buffer(&self) {
        state().unlock_video_buffer(self);
    }
}

impl VideoDriver for VideoDriverWin32OpenGl {
    fn start(&self, parm: &[&[u8]]) -> Result<(), Cow<'static, [u8]>> {
        if current_blitter().screen_depth() == 0 {
            return Err(Cow::Borrowed(b"Only real blitters supported"));
        }

        state().reset();
        gl().dc.store(null_mut(), Ordering::Relaxed);
        gl().gl_rc.store(null_mut(), Ordering::Relaxed);
        gl().context_thread.store(0, Ordering::Relaxed);
        gl().anim_buffer.set(null_mut());
        {
            let mut info = gl().driver_info.borrow_mut();
            info.clear();
            info.extend_from_slice(self.get_name().as_bytes());
        }

        let old_res = cur_resolution(); // Save current screen resolution in case of errors, as MakeWindow invalidates it.

        load_wgl_extensions();

        state().initialize(self);
        state().make_window(self, fullscreen(), true);

        // Create and initialize OpenGL context.
        if let Err(err) = self.allocate_context() {
            self.stop();
            set_cur_resolution(old_res);
            return Err(Cow::Borrowed(err.as_bytes()));
        }

        opengl::get_driver_name(|renderer, version| {
            let mut info = gl().driver_info.borrow_mut();
            info.clear();
            info.extend_from_slice(self.get_name().as_bytes());
            info.extend_from_slice(b" (");
            info.extend_from_slice(renderer);
            info.extend_from_slice(b", ");
            info.extend_from_slice(version);
            info.push(b')');
        });

        Win32VideoState::client_size_changed(self, state().width.get(), state().height.get(), true);
        // We should have a valid screen buffer now. If not, something went wrong and we should abort.
        if screen_dst_ptr().is_null() {
            self.stop();
            set_cur_resolution(old_res);
            return Err(Cow::Borrowed(b"Can't get pointer to screen buffer"));
        }
        // Main loop expects to start with the buffer unmapped.
        self.release_video_pointer();

        mark_whole_screen_dirty();

        state().base().is_game_threaded.set(
            !get_driver_param_bool(parm, b"no_threads")
                && !get_driver_param_bool(parm, b"no_thread"),
        );

        Ok(())
    }

    fn stop(&self) {
        Self::destroy_context();
        state().stop();
    }

    fn make_dirty(&self, left: i32, top: i32, width: i32, height: i32) {
        state().make_dirty(left, top, width, height);
    }

    fn main_loop(&self, session: &Session<'_>) -> Outcome {
        state().main_loop(session, self)
    }

    fn change_resolution(&self, w: i32, h: i32) -> bool {
        state().change_resolution(self, w, h)
    }

    fn toggle_fullscreen(&self, fullscreen: bool) -> bool {
        if !screen_dst_ptr().is_null() {
            self.release_video_pointer();
        }
        Self::destroy_context();
        let mut res = state().toggle_fullscreen(self, fullscreen);
        res &= self.allocate_context().is_ok();
        Win32VideoState::client_size_changed(self, state().width.get(), state().height.get(), true);
        res
    }

    #[expect(unsafe_code, reason = "calls wglSwapIntervalEXT if bound")]
    fn toggle_vsync(&self, vsync: bool) {
        // SAFETY: The module's contract: main thread only.
        let swap_interval = unsafe { &*WGL_SWAP_INTERVAL_EXT.get() }.get();
        if let Some(wgl_swap_interval_ext) = swap_interval {
            // SAFETY: Active OpenGL context on the main thread.
            unsafe { wgl_swap_interval_ext(c_int::from(vsync)) };
        } else if vsync {
            debug!(
                driver,
                0, "OpenGL: Vsync requested, but not supported by driver"
            );
        }
    }

    fn after_blitter_change(&self) -> bool {
        native_assert!(current_blitter().screen_depth() != 0);
        Win32VideoState::client_size_changed(self, state().width.get(), state().height.get(), true);
        true
    }

    fn claim_mouse_pointer(&self) -> bool {
        Win32VideoState::claim_mouse_pointer()
    }

    fn use_system_cursor(&self) -> bool {
        true
    }

    fn has_anim_buffer(&self) -> bool {
        true
    }

    fn get_anim_buffer(&self) -> *mut u8 {
        gl().anim_buffer.get()
    }

    fn edit_box_lost_focus(&self) {
        state().edit_box_lost_focus();
    }

    fn get_list_of_monitor_refresh_rates(&self) -> Vec<i32> {
        Win32VideoState::get_list_of_monitor_refresh_rates()
    }

    fn get_name(&self) -> &'static str {
        "win32-opengl"
    }

    fn with_info_string(&self, sink: &mut dyn FnMut(&[u8])) {
        sink(&gl().driver_info.borrow());
    }

    fn game_loop_pause(&self) {
        state().base().game_loop_pause();
    }

    fn lock_video_buffer(&self) -> bool {
        state().lock_video_buffer(self)
    }

    fn unlock_video_buffer(&self) {
        state().unlock_video_buffer(self);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_metadata_and_pixel_format_descriptor() {
        let f = factory();
        assert_eq!(f.priority, 10);
        assert_eq!(f.name, b"win32-opengl");
        assert_eq!(f.description, b"Win32 OpenGL Video Driver");

        let pfd = opengl_pixel_format_descriptor();
        assert_eq!(usize::from(pfd.nSize), size_of::<PIXELFORMATDESCRIPTOR>());
        assert_eq!(pfd.nVersion, 1);
        assert_eq!(
            pfd.dwFlags,
            PFD_DRAW_TO_WINDOW
                | PFD_SUPPORT_OPENGL
                | PFD_DOUBLEBUFFER
                | PFD_DEPTH_DONTCARE
                | PFD_SUPPORT_COMPOSITION
        );
        assert_eq!(pfd.iPixelType, PFD_TYPE_RGBA);
        assert_eq!(pfd.cColorBits, 24);
        assert_eq!(pfd.iLayerType, PFD_MAIN_PLANE as u8);
    }
}
