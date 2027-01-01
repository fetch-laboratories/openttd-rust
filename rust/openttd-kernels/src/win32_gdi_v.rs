/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GDI backend of the Windows video driver (`video/win32_v.h`, `video/win32_v.cpp`).
//!
//! # Contract
//!
//! All Win32 GDI calls and fields of [`GdiState`] run on the main thread under the contract of
//! [`crate::win32_v`] and [`crate::video_driver`], except `dib_sect` and `gdi_palette` are atomic
//! so any-thread fatal-error `Stop` reads them without a data race.

use crate::blitter::{PaletteAnimation, current_blitter};
use crate::driver::{
    DriverFactory, cur_resolution_height, cur_resolution_width, get_driver_param_bool,
};
use crate::error_func::user_error;
use crate::framerate_type::PerformanceMeasurer;
use crate::game_state::GameState;
use crate::geometry_func::is_empty_rect;
use crate::geometry_type::Rect;
use crate::gfx_func::screen::{fullscreen, mark_whole_screen_dirty, screen_address, screen_size};
use crate::math::align;
use crate::palette::copy_palette;
use crate::raw_field::write_field;
use crate::services_assert::{native_assert, not_reached};
use crate::session::{Outcome, Session};
use crate::video_driver::{GuiTick, VideoDriver};
use crate::win32_v::{
    Win32Backend, Win32VideoState, WndProcTarget, with_local_palette, with_local_palette_ref,
};
use std::borrow::Cow;
use std::cell::Cell;
use std::ffi::c_void;
use std::mem::{MaybeUninit, zeroed};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicPtr, Ordering};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFOHEADER, BitBlt, CreateCompatibleDC, CreateDIBSection, CreatePalette,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetWindowDC, HDC,
    PALETTEENTRY, RGBQUAD, RealizePalette, ReleaseDC, SRCCOPY, SelectObject, SelectPalette,
    SetDIBColorTable,
};

/// `VideoDriver_Win32GDI`: the GDI video driver for Windows.
struct VideoDriverWin32Gdi;

/// Static thin-pointer slot for publishing the active driver atomically.
static DRIVER: &dyn VideoDriver = &VideoDriverWin32Gdi;

/// Base state of `VideoDriver_Win32GDI`.
static STATE: GameState<Win32VideoState> = GameState::new(Win32VideoState::new(false));

/// Dispatch descriptor stored in `GWLP_USERDATA` for `VideoDriver_Win32GDI`.
static GDI_TARGET: WndProcTarget = WndProcTarget {
    state,
    backend: &VideoDriverWin32Gdi,
};

/// GDI-specific state of `VideoDriver_Win32GDI`.
struct GdiState {
    /// System bitmap object referencing our rendering buffer (`dib_sect`), atomic for any-thread
    /// fatal-error `Stop`.
    dib_sect: AtomicPtr<c_void>,
    /// Palette object for 8bpp blitter (`gdi_palette`), atomic for any-thread fatal-error `Stop`.
    gdi_palette: AtomicPtr<c_void>,
    /// Internal rendering buffer (`buffer_bits`).
    buffer_bits: Cell<*mut c_void>,
}

static GDI: GameState<GdiState> = GameState::new(GdiState {
    dib_sect: AtomicPtr::new(null_mut()),
    gdi_palette: AtomicPtr::new(null_mut()),
    buffer_bits: Cell::new(null_mut()),
});

/// Stack-allocated `BITMAPINFO` with 256 `RGBQUAD` entries (`sizeof(BITMAPINFOHEADER) + 256 * sizeof(RGBQUAD)`).
#[repr(C)]
struct BitmapInfo256 {
    header: BITMAPINFOHEADER,
    colors: [RGBQUAD; 256],
}

/// Stack-allocated `LOGPALETTE` with 256 `PALETTEENTRY` entries.
#[repr(C)]
struct LogPalette256 {
    version: u16,
    num_entries: u16,
    entries: [PALETTEENTRY; 256],
}

/// `FVideoDriver_Win32GDI`: the factory for Windows' GDI video driver.
pub(crate) const fn factory() -> DriverFactory {
    crate::video_driver::factory(9, "win32", "Win32 GDI Video Driver", &DRIVER, false)
}

/// Borrow [`STATE`].
#[expect(unsafe_code, reason = "borrows the driver's main-thread state")]
fn state() -> &'static Win32VideoState {
    // SAFETY: The module's contract.
    unsafe { &*STATE.get() }
}

/// Borrow [`GDI`].
#[expect(unsafe_code, reason = "borrows the driver's main-thread GDI handles")]
fn gdi() -> &'static GdiState {
    // SAFETY: The module's contract: every field is a `Cell` accessed on the main thread.
    unsafe { &*GDI.get() }
}

impl VideoDriverWin32Gdi {
    /// `VideoDriver_Win32GDI::MakePalette`.
    #[expect(unsafe_code, reason = "creates a 256-entry Win32 GDI palette")]
    fn make_palette() {
        with_local_palette(|local| copy_palette(local, true));

        let mut pal = LogPalette256 {
            version: 0x300,
            num_entries: 256,
            entries: [PALETTEENTRY {
                peRed: 0,
                peGreen: 0,
                peBlue: 0,
                peFlags: 0,
            }; 256],
        };

        with_local_palette_ref(|local| {
            for (dst, src) in pal.entries.iter_mut().zip(&local.palette) {
                dst.peRed = src.r;
                dst.peGreen = src.g;
                dst.peBlue = src.b;
                dst.peFlags = 0;
            }
        });

        // SAFETY: `LogPalette256` has the exact layout of `LOGPALETTE` with 256 entries.
        let handle = unsafe { CreatePalette((&raw const pal).cast()) };
        gdi().gdi_palette.store(handle, Ordering::Relaxed);
        if handle.is_null() {
            user_error(b"CreatePalette failed!\n");
        }
    }

    /// `VideoDriver_Win32GDI::UpdatePalette`.
    #[expect(unsafe_code, reason = "updates the DIB colour table in GDI")]
    fn update_palette(dc: HDC, start: u32, count: u32) {
        let mut rgb = [RGBQUAD {
            rgbBlue: 0,
            rgbGreen: 0,
            rgbRed: 0,
            rgbReserved: 0,
        }; 256];

        with_local_palette_ref(|local| {
            let start_idx = start as usize;
            let count_idx = count as usize;
            for (dst, src) in rgb[..count_idx]
                .iter_mut()
                .zip(&local.palette[start_idx..start_idx + count_idx])
            {
                dst.rgbRed = src.r;
                dst.rgbGreen = src.g;
                dst.rgbBlue = src.b;
                dst.rgbReserved = 0;
            }
        });

        // SAFETY: `dc` has the DIB section selected and `rgb` holds at least `count` entries.
        unsafe { SetDIBColorTable(dc, start, count, rgb.as_ptr()) };
    }
}

impl Win32Backend for VideoDriverWin32Gdi {
    #[expect(
        unsafe_code,
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        clippy::cast_sign_loss,
        reason = "allocates a Win32 DIB section; sizeof(BITMAPINFOHEADER) fits in u32 and width aligns to 4"
    )]
    fn allocate_backing_store(&self, w: i32, h: i32, force: bool) -> bool {
        let bpp = current_blitter().screen_depth();

        let w = w.max(64);
        let h = h.max(64);

        if !force && screen_size() == (w, h) {
            return false;
        }

        // SAFETY: `BitmapInfo256` is a POD C struct with `BITMAPINFOHEADER` + 256 `RGBQUAD`s.
        let mut bi: BitmapInfo256 = unsafe { zeroed() };
        bi.header.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        state().width.set(w);
        state().height.set(h);
        bi.header.biWidth = w;
        bi.header.biHeight = -h;
        bi.header.biPlanes = 1;
        bi.header.biBitCount = u16::from(bpp);
        bi.header.biCompression = BI_RGB;

        let old_dib = gdi().dib_sect.load(Ordering::Relaxed);
        if !old_dib.is_null() {
            // SAFETY: `old_dib` was allocated by `CreateDIBSection` and is no longer selected.
            unsafe { DeleteObject(old_dib) };
        }

        // SAFETY: `GetDC(null)` returns the screen DC; `bi` has the layout of `BITMAPINFO`.
        let dc = unsafe { GetDC(null_mut()) };
        let mut bits: *mut c_void = null_mut();
        // SAFETY: `dc` is live, `bi` is initialized, and `bits` is writable.
        let dib = unsafe {
            CreateDIBSection(
                dc,
                (&raw const bi).cast(),
                DIB_RGB_COLORS,
                &raw mut bits,
                null_mut(),
                0,
            )
        };
        gdi().dib_sect.store(dib, Ordering::Relaxed);
        gdi().buffer_bits.set(bits);
        if dib.is_null() {
            user_error(b"CreateDIBSection failed");
        }
        // SAFETY: Releases the screen DC obtained from `GetDC(null)`.
        unsafe { ReleaseDC(null_mut(), dc) };

        let pitch = if bpp == 8 {
            align(w as usize, 4) as i32
        } else {
            w
        };
        let screen = screen_address();
        write_field!(screen, width, w);
        write_field!(screen, pitch, pitch);
        write_field!(screen, height, h);
        write_field!(screen, dst_ptr, self.get_video_pointer());

        true
    }

    fn get_video_pointer(&self) -> *mut c_void {
        gdi().buffer_bits.get()
    }

    #[expect(unsafe_code, reason = "realizes the GDI palette on the window DC")]
    fn palette_changed(&self, hwnd: HWND) {
        // SAFETY: `hwnd` is a live window handle and `gdi_palette` is the driver's palette.
        let changed = unsafe {
            let h_dc = GetWindowDC(hwnd);
            let h_old_palette = SelectPalette(h_dc, gdi().gdi_palette.load(Ordering::Relaxed), 0);
            let n_changed = RealizePalette(h_dc);

            SelectPalette(h_dc, h_old_palette, 1);
            ReleaseDC(hwnd, h_dc);
            n_changed
        };
        if changed != 0 {
            let (width, height) = screen_size();
            state().make_dirty(0, 0, width, height);
        }
    }

    fn wnd_proc_target(&self) -> &'static WndProcTarget {
        &GDI_TARGET
    }
}

impl GuiTick for VideoDriverWin32Gdi {
    fn lock_video_buffer(&self) -> bool {
        state().lock_video_buffer(self)
    }

    fn poll_event(&self) -> bool {
        Win32VideoState::poll_event()
    }

    fn input_loop(&self) {
        state().input_loop();
    }

    fn populate_system_sprites(&self) {}

    fn check_palette_anim(&self) {
        state().check_palette_anim();
    }

    #[expect(
        unsafe_code,
        reason = "records PFE_VIDEO measurement and blits the DIB section to the Win32 window"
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

        if is_empty_rect(&state().dirty_rect.get()) {
            return;
        }

        let wnd = state().main_wnd.load(Ordering::Relaxed);
        // SAFETY: `wnd`, `dib_sect`, and `gdi_palette` are live main-thread GDI handles.
        let (dc, dc2, old_bmp, old_palette) = unsafe {
            let dc = GetDC(wnd);
            let dc2 = CreateCompatibleDC(dc);
            let old_bmp = SelectObject(dc2, gdi().dib_sect.load(Ordering::Relaxed));
            let old_palette = SelectPalette(dc, gdi().gdi_palette.load(Ordering::Relaxed), 0);
            (dc, dc2, old_bmp, old_palette)
        };

        let (first_dirty, count_dirty) =
            with_local_palette_ref(|local| (local.first_dirty, local.count_dirty));
        if count_dirty != 0 {
            let blitter = current_blitter();

            match blitter.use_palette_animation() {
                PaletteAnimation::VideoBackend => {
                    Self::update_palette(
                        dc2,
                        first_dirty.cast_unsigned(),
                        count_dirty.cast_unsigned(),
                    );
                }
                PaletteAnimation::Blitter => {
                    // End the `LOCAL_PALETTE` borrow before blitter dispatch, which may reenter
                    // `VideoDriver::make_dirty` (for example in `bpp32_anim`).
                    let palette = with_local_palette_ref(Clone::clone);
                    blitter.palette_animate(&palette);
                }
                PaletteAnimation::None => {}
                _ => not_reached(),
            }
            with_local_palette(|local| local.count_dirty = 0);
        }

        // SAFETY: Blits the DIB section into the window DC and releases GDI objects in order.
        unsafe {
            BitBlt(
                dc,
                0,
                0,
                state().width.get(),
                state().height.get(),
                dc2,
                0,
                0,
                SRCCOPY,
            );
            SelectPalette(dc, old_palette, 1);
            SelectObject(dc2, old_bmp);
            DeleteDC(dc2);

            ReleaseDC(wnd, dc);
        }

        state().dirty_rect.set(Rect::default());
    }

    fn unlock_video_buffer(&self) {
        state().unlock_video_buffer(self);
    }
}

impl VideoDriver for VideoDriverWin32Gdi {
    fn start(&self, parm: &[&[u8]]) -> Result<(), Cow<'static, [u8]>> {
        if current_blitter().screen_depth() == 0 {
            return Err(Cow::Borrowed(b"Only real blitters supported"));
        }

        state().reset();
        gdi().dib_sect.store(null_mut(), Ordering::Relaxed);
        gdi().gdi_palette.store(null_mut(), Ordering::Relaxed);
        gdi().buffer_bits.set(null_mut());

        state().initialize(self);

        Self::make_palette();
        self.allocate_backing_store(
            cur_resolution_width().cast_signed(),
            cur_resolution_height().cast_signed(),
            false,
        );
        state().make_window(self, fullscreen(), true);

        mark_whole_screen_dirty();

        state().base().is_game_threaded.set(
            !get_driver_param_bool(parm, b"no_threads")
                && !get_driver_param_bool(parm, b"no_thread"),
        );

        Ok(())
    }

    #[expect(unsafe_code, reason = "deletes GDI palette and DIB section handles")]
    fn stop(&self) {
        let pal = gdi().gdi_palette.load(Ordering::Relaxed);
        let dib = gdi().dib_sect.load(Ordering::Relaxed);
        // SAFETY: Matches original read-only `Stop`; `DeleteObject(nullptr)` is a Win32 no-op.
        unsafe {
            DeleteObject(pal);
            DeleteObject(dib);
        }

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
        state().toggle_fullscreen(self, fullscreen)
    }

    fn after_blitter_change(&self) -> bool {
        native_assert!(current_blitter().screen_depth() != 0);
        let (width, height) = screen_size();
        self.allocate_backing_store(width, height, true)
            && state().make_window(self, fullscreen(), false)
    }

    fn claim_mouse_pointer(&self) -> bool {
        Win32VideoState::claim_mouse_pointer()
    }

    fn edit_box_lost_focus(&self) {
        state().edit_box_lost_focus();
    }

    fn get_list_of_monitor_refresh_rates(&self) -> Vec<i32> {
        Win32VideoState::get_list_of_monitor_refresh_rates()
    }

    fn get_name(&self) -> &'static str {
        "win32"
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
    use crate::blitter::{BuildFeatures, select_blitter_with};
    use crate::driver::resolutions;
    use crate::gfx_func::screen::screen_pitch;
    use crate::win32_v::{find_resolutions, register_wnd_class};
    use std::ptr::null;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, GWLP_USERDATA, GetWindowLongPtrW, WS_OVERLAPPEDWINDOW,
    };
    use windows_sys::w;

    const PLAIN: BuildFeatures = BuildFeatures {
        with_dedicated: false,
        with_opengl: false,
        with_sse: false,
    };

    #[test]
    #[expect(
        unsafe_code,
        reason = "exercises real Win32 GDI window, DIB section, palette, and BitBlt lifecycle"
    )]
    fn gdi_window_backing_store_palette_paint_and_monitor_queries() {
        let f = factory();
        assert_eq!(f.name, b"win32");
        assert_eq!(f.priority, 9);

        register_wnd_class();

        // Screen metrics, resolution enumeration, and monitor refresh rate queries succeed.
        let screen_dim = Win32VideoState::get_screen_size();
        assert!(screen_dim.width > 0 && screen_dim.height > 0);
        find_resolutions(32);
        assert_ne!(resolutions(), []);
        let _rates = Win32VideoState::get_list_of_monitor_refresh_rates();

        // Create a real hidden window and verify WM_CREATE populated GWLP_USERDATA.
        // SAFETY: `"OTTD"` class is registered; `GDI_TARGET` is static.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                w!("OTTD"),
                w!("OpenTTD GDI test"),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                160,
                120,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                std::ptr::from_ref(&GDI_TARGET).cast(),
            )
        };
        assert!(!hwnd.is_null(), "CreateWindowExW failed");
        // SAFETY: `hwnd` is live.
        let stored = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
        assert_eq!(
            stored.cast_unsigned(),
            std::ptr::from_ref(&GDI_TARGET).expose_provenance()
        );
        state().main_wnd.store(hwnd, Ordering::Relaxed);

        // 8bpp backing store enforces Align(w, 4) pitch and clamps below 64x64.
        assert!(select_blitter_with(PLAIN, b"8bpp-optimized").is_some());
        VideoDriverWin32Gdi::make_palette();
        assert!(!gdi().gdi_palette.load(Ordering::Relaxed).is_null());

        assert!(VideoDriverWin32Gdi.allocate_backing_store(65, 40, true));
        assert_eq!(screen_size(), (65, 64));
        assert_eq!(screen_pitch(), 68);
        assert!(!gdi().dib_sect.load(Ordering::Relaxed).is_null());
        assert!(!VideoDriverWin32Gdi.get_video_pointer().is_null());

        // Paint exercises UpdatePalette (8bpp VideoBackend) and BitBlt, then clears dirty_rect.
        VideoDriverWin32Gdi.make_dirty(0, 0, 65, 64);
        assert!(!is_empty_rect(&state().dirty_rect.get()));
        VideoDriverWin32Gdi.paint();
        assert!(is_empty_rect(&state().dirty_rect.get()));

        // 32bpp backing store uses pitch == width.
        assert!(select_blitter_with(PLAIN, b"32bpp-optimized").is_some());
        assert!(VideoDriverWin32Gdi.allocate_backing_store(101, 70, true));
        assert_eq!(screen_size(), (101, 70));
        assert_eq!(screen_pitch(), 101);
        VideoDriverWin32Gdi.make_dirty(0, 0, 101, 70);
        VideoDriverWin32Gdi.paint();
        assert!(is_empty_rect(&state().dirty_rect.get()));

        // Clean up GDI handles and window.
        let pal = gdi().gdi_palette.swap(null_mut(), Ordering::Relaxed);
        let dib = gdi().dib_sect.swap(null_mut(), Ordering::Relaxed);
        // SAFETY: Handles are live and created above.
        unsafe {
            DeleteObject(pal);
            DeleteObject(dib);
            DestroyWindow(state().main_wnd.swap(null_mut(), Ordering::Relaxed));
        }
    }
}
