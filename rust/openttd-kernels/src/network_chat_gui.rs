/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! On-screen chat message overlay (`network/network_chat_gui.cpp`): the list of recent messages,
//! their expiry timer, and drawing/undrawing the box directly on `_screen`. The chat input window
//! itself lives in `openttd-gui/src/network_chat_gui.rs`.
//!
//! Contract: every entry runs with the game-state mutex held. No borrow of [`CHAT_BOX`] spans
//! `undraw_mouse_cursor`, a window lookup, or a blitter/video-driver service call; drawing text
//! enters no window and adds no message, so the messages stay borrowed while they are drawn.

use crate::alloc_type::ReusableBuffer;
use crate::blitter::current_blitter;
use crate::console_func::iconsole_mode;
use crate::console_type::IConsoleModes;
use crate::fontcache::get_height;
use crate::game_state::GameState;
use crate::geometry_type::{PointDimension, Rect};
use crate::gfx_func::cursor::{cursor, undraw_mouse_cursor};
use crate::gfx_func::screen::{draw_to_screen, screen, screen_size};
use crate::gfx_func::shapes::gfx_fill_rect;
use crate::gfx_func::text::{TextStyle, draw_string_multi_line, get_string_line_count};
use crate::gfx_type::{Fill, FontSize, StringAlignment, TextColour};
use crate::misc::steady_clock_nanoseconds;
use crate::network::networking;
use crate::settings_type::settings_client;
use crate::sprites::PALETTE_TO_TRANSPARENT;
use crate::strings_func::get_string;
use crate::strings_type::StringParameterData;
use crate::table::strings::STR_JUST_RAW_STRING;
use crate::window_func::find_window_by_class;
use crate::window_type::WindowClass;
use crate::zoom_func::scale_gui_trad;
use std::collections::VecDeque;

/// `NETWORK_CHAT_LINE_SPACING`: spacing between chat lines.
const NETWORK_CHAT_LINE_SPACING: i32 = 3;

/// Nanoseconds in one second, for `std::chrono::seconds(duration)`.
const NANOSECONDS_PER_SECOND: i64 = 1_000_000_000;

/// `ChatMessage`: container for a message.
struct ChatMessage {
    /// The action message.
    message: Vec<u8>,
    /// The colour of the message.
    colour: TextColour,
    /// The time to remove the message (`steady_clock` nanoseconds).
    remove_time: i64,
}

/// Process-wide state of the chat message overlay (`network_chat_gui.cpp`).
struct ChatBox {
    /// `_chatmsg_list`: the actual chat message list.
    list: VecDeque<ChatMessage>,
    /// `_chatmessage_dirty`: does the chat message need repainting?
    dirty: bool,
    /// `_chatmessage_visible`: is a chat message visible.
    visible: bool,
    /// `MAX_CHAT_MESSAGES`: the limit of chat messages to show.
    max_messages: u32,
    /// `_chatmessage_dirty_time`: time the chat history was marked dirty (`steady_clock` ns).
    /// Used to determine if expired messages have recently expired and should cause a redraw to
    /// hide them.
    dirty_time: i64,
    /// `_chatmsg_box`: the chatbox grows from the bottom so the coordinates are pixels from the
    /// left and pixels from the bottom. The height is the maximum height.
    box_rect: PointDimension,
    /// `_chatmessage_backup`: backup in case text is moved.
    backup: ReusableBuffer<u8>,
}

static CHAT_BOX: GameState<ChatBox> = GameState::new(ChatBox {
    list: VecDeque::new(),
    dirty: false,
    visible: false,
    max_messages: 0,
    dirty_time: 0,
    box_rect: PointDimension {
        x: 0,
        y: 0,
        width: 0,
        height: 0,
    },
    backup: ReusableBuffer::new(),
});

/// Borrow [`CHAT_BOX`] for a synchronous operation that does not reenter this module.
#[expect(unsafe_code, reason = "borrows the module's static")]
fn with_chat_box<R>(access: impl FnOnce(&mut ChatBox) -> R) -> R {
    // SAFETY: The module's contract; the borrow ends with `access`.
    access(unsafe { &mut *CHAT_BOX.get() })
}

/// `HaveChatMessages`: test if there are any chat messages to display. `show_all` is set if all
/// messages should be included, instead of unexpired only.
fn have_chat_messages(list: &VecDeque<ChatMessage>, show_all: bool) -> bool {
    if show_all {
        return !list.is_empty();
    }

    let now = steady_clock_nanoseconds();
    list.iter().any(|cmsg| cmsg.remove_time >= now)
}

/// Clip `_chatmsg_box` to the current screen bounds, returning `None` when nothing fits.
fn clipped_box(box_rect: PointDimension, screen_w: i32, screen_h: i32) -> Option<PointDimension> {
    let x = box_rect.x;
    let mut y = screen_h
        .wrapping_sub(box_rect.y)
        .wrapping_sub(box_rect.height);
    let mut width = box_rect.width;
    let mut height = box_rect.height;
    if y < 0 {
        height = height.wrapping_add(y).max(box_rect.height.min(screen_h));
        y = 0;
    }
    if x.wrapping_add(width) >= screen_w {
        width = screen_w.wrapping_sub(x);
    }
    if width <= 0 || height <= 0 {
        return None;
    }
    Some(PointDimension {
        x,
        y,
        width,
        height,
    })
}

/// `NetworkAddChatMessage`: add a text message to the 'chat window' to be shown.
/// - `colour`: the colour this message is to be shown in.
/// - `duration`: the duration of the chat message in seconds.
/// - `message`: message itself.
pub(crate) fn network_add_chat_message(colour: TextColour, duration: u32, message: &[u8]) {
    #[cfg(test)]
    crate::news_func::testing::note_chat_message(colour, duration, message);

    with_chat_box(|chat| {
        if chat.list.len() == chat.max_messages as usize {
            let _ = chat.list.pop_back();
        }

        let remove_time = steady_clock_nanoseconds()
            .wrapping_add(i64::from(duration).wrapping_mul(NANOSECONDS_PER_SECOND));
        chat.list.push_front(ChatMessage {
            message: message.to_vec(),
            colour,
            remove_time,
        });

        chat.dirty_time = steady_clock_nanoseconds();
        chat.dirty = true;
    });
}

/// `NetworkReInitChatBoxSize`: initialize all font-dependent chat box sizes.
pub(crate) fn network_reinit_chat_box_size() {
    let char_height = get_height(FontSize::FS_NORMAL);
    let line_step = char_height.wrapping_add(scale_gui_trad(NETWORK_CHAT_LINE_SPACING));
    let extra = scale_gui_trad(4);
    with_chat_box(|chat| {
        chat.box_rect.y = 3_i32.wrapping_mul(char_height);
        chat.box_rect.height = chat
            .max_messages
            .cast_signed()
            .wrapping_mul(line_step)
            .wrapping_add(extra);
    });
}

/// `NetworkInitChatMessage`: initialize all buffers of the chat visualisation.
pub(crate) fn network_init_chat_message() {
    let gui = &settings_client().gui;
    let max_messages = u32::from(gui.network_chat_box_height.get());
    let width_pct = i32::from(gui.network_chat_box_width_pct.get());
    let x = scale_gui_trad(10);
    let screen_width = screen_size().0;

    with_chat_box(|chat| {
        chat.max_messages = max_messages;
        chat.list.clear();
        chat.box_rect.x = x;
        chat.box_rect.width = width_pct.wrapping_mul(screen_width) / 100;
    });
    network_reinit_chat_box_size();
    with_chat_box(|chat| {
        chat.visible = false;
    });
}

/// `NetworkUndrawChatMessage`: hide the chatbox.
pub(crate) fn network_undraw_chat_message() {
    let screen = screen();
    let box_rect = with_chat_box(|chat| chat.box_rect);

    /* Sometimes we also need to hide the cursor
     *   This is because both textmessage and the cursor take a shot of the
     *   screen before drawing.
     *   Now the textmessage takes its shot and paints its data before the cursor
     *   does, so in the shot of the cursor is the screen-data of the textmessage
     *   included when the cursor hangs somewhere over the textmessage. To
     *   avoid wrong repaints, we undraw the cursor in that case, and everything
     *   looks nicely ;)
     * (and now hope this story above makes sense to you ;))
     */
    let cursor = cursor();
    if cursor.visible.get() {
        let (pos, size) = (cursor.draw_pos.get(), cursor.draw_size.get());
        if pos.x.wrapping_add(size.x) >= box_rect.x
            && pos.x <= box_rect.x.wrapping_add(box_rect.width)
            && pos.y.wrapping_add(size.y)
                >= screen
                    .height
                    .wrapping_sub(box_rect.y)
                    .wrapping_sub(box_rect.height)
            && pos.y <= screen.height.wrapping_sub(box_rect.y)
        {
            undraw_mouse_cursor();
        }
    }

    if with_chat_box(|chat| chat.visible) {
        let blitter = current_blitter();
        let Some(rect) = clipped_box(box_rect, screen.width, screen.height) else {
            return;
        };

        let backup = with_chat_box(|chat| {
            chat.visible = false;
            chat.backup.as_ptr()
        });
        // Put our 'shot' back to the screen
        blitter.copy_from_buffer(
            blitter.move_to(screen.dst_ptr, rect.x, rect.y),
            backup.cast(),
            rect.width,
            rect.height,
        );
        // And make sure it is updated next time
        crate::video_driver::instance().make_dirty(rect.x, rect.y, rect.width, rect.height);

        with_chat_box(|chat| {
            chat.dirty_time = steady_clock_nanoseconds();
            chat.dirty = true;
        });
    }
}

/// `if (_networking) NetworkUndrawChatMessage()`.
pub(crate) fn network_undraw_chat_message_if_networking() {
    if networking() {
        network_undraw_chat_message();
    }
}

/// `network_message_expired_interval`: check if a message is expired on a regular interval.
pub(crate) fn expire_chat_messages() {
    let now = steady_clock_nanoseconds();
    with_chat_box(|chat| {
        for cmsg in &chat.list {
            // Message has expired, remove from the list
            if now > cmsg.remove_time && chat.dirty_time < cmsg.remove_time {
                chat.dirty_time = now;
                chat.dirty = true;
                break;
            }
        }
    });
}

/// `NetworkDrawChatMessage`: draw the chat message-box.
pub(crate) fn network_draw_chat_message() {
    if !with_chat_box(|chat| chat.dirty) {
        return;
    }

    let show_all = find_window_by_class(WindowClass::WC_SEND_NETWORK_MSG).is_some();

    // First undraw if needed
    network_undraw_chat_message();

    if iconsole_mode() == IConsoleModes::ICONSOLE_FULL {
        return;
    }

    // Check if we have anything to draw at all
    if !with_chat_box(|chat| have_chat_messages(&chat.list, show_all)) {
        return;
    }

    let screen = screen();
    let box_rect = with_chat_box(|chat| chat.box_rect);
    let Some(rect) = clipped_box(box_rect, screen.width, screen.height) else {
        return;
    };

    // Make a copy of the screen as it is before painting (for undraw)
    let blitter = current_blitter();
    let count = blitter.buffer_size(rect.width.cast_unsigned(), rect.height.cast_unsigned());
    let buffer = with_chat_box(|chat| chat.backup.allocate(count).as_mut_ptr());
    blitter.copy_to_buffer(
        blitter.move_to(screen.dst_ptr, rect.x, rect.y),
        buffer.cast(),
        rect.width,
        rect.height,
    );

    draw_to_screen(); // switch to _screen painting

    let now = steady_clock_nanoseconds();
    let char_height = get_height(FontSize::FS_NORMAL);
    let text_left = box_rect.x.wrapping_add(scale_gui_trad(3));
    let text_right = box_rect.x.wrapping_add(box_rect.width).wrapping_sub(1);
    let align = StringAlignment::SA_LEFT
        .with(StringAlignment::SA_BOTTOM)
        .with(StringAlignment::SA_FORCE);

    with_chat_box(|chat| {
        let mut string_height: i32 = 0;
        for cmsg in &chat.list {
            if !show_all && cmsg.remove_time < now {
                continue;
            }
            let text = get_string(
                STR_JUST_RAW_STRING,
                [StringParameterData::String(&cmsg.message)],
            );
            string_height = string_height.wrapping_add(
                get_string_line_count(&text, rect.width.wrapping_sub(1))
                    .wrapping_mul(char_height)
                    .wrapping_add(NETWORK_CHAT_LINE_SPACING),
            );
        }

        let max_height = chat.max_messages.wrapping_mul(
            char_height
                .wrapping_add(NETWORK_CHAT_LINE_SPACING)
                .cast_unsigned(),
        );
        let string_height = string_height.cast_unsigned().min(max_height).cast_signed();

        let top = screen
            .height
            .wrapping_sub(box_rect.y)
            .wrapping_sub(string_height)
            .wrapping_sub(2);
        let bottom = screen.height.wrapping_sub(box_rect.y).wrapping_sub(2);
        // Paint a half-transparent box behind the chat messages
        gfx_fill_rect(
            Rect {
                left: box_rect.x,
                top: top.wrapping_sub(2),
                right: text_right,
                bottom,
            },
            Fill::Recolour(PALETTE_TO_TRANSPARENT), // black, but with some alpha for background
        );

        // Paint the chat messages starting with the lowest at the bottom
        let mut ypos = bottom.wrapping_sub(2);

        for cmsg in &chat.list {
            if !show_all && cmsg.remove_time < now {
                continue;
            }
            ypos = draw_string_multi_line(
                Rect {
                    left: text_left,
                    top,
                    right: text_right,
                    bottom: ypos,
                },
                &cmsg.message,
                TextStyle {
                    colour: cmsg.colour,
                    align,
                    ..TextStyle::DEFAULT
                },
            )
            .wrapping_sub(NETWORK_CHAT_LINE_SPACING);
            if ypos < top {
                break;
            }
        }
    });

    // Make sure the data is updated next flush
    crate::video_driver::instance().make_dirty(rect.x, rect.y, rect.width, rect.height);

    with_chat_box(|chat| {
        chat.visible = true;
        chat.dirty = false;
    });
}
