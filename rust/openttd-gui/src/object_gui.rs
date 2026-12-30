/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The GUI for objects (`object_gui.cpp`): the picker of objects.
//!
//! # Safety
//! The statics of this module are read and written on the thread that holds the game state alone, by
//! one load or store each.

use crate::newgrf_badge_gui::draw_badge_name_list;
use crate::picker_gui::{
    HasPicker, PCWHK_FOCUS_FILTER_BOX, PREVIEW_BOTTOM, PREVIEW_HEIGHT, PREVIEW_LEFT, PREVIEW_WIDTH,
    PickerCallbacks, PickerTimers, PickerWindow, current_matrix_element, invalidate_picker_data,
    make_picker_class_widgets, make_picker_type_widgets, matrix_widget, picker_invalidations,
};
use openttd_core::bitmath_func::{gb, has_bit};
use openttd_kernels::gfx_type::{Colours, StringAlignment, TextColour};
use openttd_kernels::gui_api::{
    BadgeSpan, CmdBuildObject, CmdBuildObjectArea, CommandCallback, EventState, GameState,
    HighLightStyle, Hotkey, HotkeyList, NWidgetPart, OBJECT_CLASS_ITEMS, OBJECT_PICKER, PAL_NONE,
    Picker, PickerInvalidation, PickerInvalidations, PickerItem, PickerItems, Point, PostedCommand,
    Rect, RustWindowDesc, SPR_CURSOR_TRANSMITTER, TextStyle, ViewportDragDropSelectionProcess,
    ViewportPlaceMethod, WidgetDimensions, WidgetID, WidgetSize, WidgetType, WindowClass,
    WindowDefaultFlag, WindowDefaultFlags, WindowHandler, WindowNumber, WindowPosition, WindowRef,
    allocate_window_desc_front, ctrl_pressed, draw_clipped_to, draw_object_in_gui,
    draw_string_multi_line, error_unknown_callback_result, game_mode,
    get_grf_string_with_text_stack, get_string, iterate_own_object_specs, new_window,
    reset_object_to_place, scale_gui_trad, set_object_to_place_wnd, set_tile_select_size,
    settings_game, snd_click_beep, vp_select_tiles_with_method, vp_start_place_sizing,
    widget_dimensions,
};
use openttd_kernels::newgrf::GrfSpecFeature;
use openttd_kernels::newgrf_callbacks::{CALLBACK_FAILED, CallbackID, ObjectCallbackMask};
use openttd_kernels::newgrf_object::{
    OBJECT_SIZE_1X1, ObjectClassID, ObjectSpecRef, object_class_name,
};
use openttd_kernels::newgrf_text_type::GRFStringID;
use openttd_kernels::openttd::GameMode;
use openttd_kernels::services_assert::{native_assert, shared};
use openttd_kernels::strings_type::StringID;
use openttd_kernels::strings_type::StringParameterData::Integer;
use openttd_kernels::table::strings::{
    STR_ERROR_CAN_T_BUILD_OBJECT, STR_NULL, STR_OBJECT_BUILD_CAPTION,
    STR_OBJECT_BUILD_PREVIEW_TOOLTIP, STR_OBJECT_BUILD_SIZE, STR_PICKER_OBJECT_CLASS_TOOLTIP,
    STR_PICKER_OBJECT_TYPE_TOOLTIP, STR_STATION_BUILD_ORIENTATION,
    STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS,
};
use openttd_kernels::tile_type::TileIndex;
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, nwidget, nwidget_function, nwidget_id, set_alignment, set_fill,
    set_padding_rect, set_pip, set_pip_ratio, set_resize, set_string_tip, set_tool_tip,
};
use openttd_kernels::widgets::{
    WID_BO_INFO, WID_BO_OBJECT_MATRIX, WID_BO_OBJECT_SIZE, WID_BO_OBJECT_SPRITE,
};
use openttd_kernels::zoom_func::scale_sprite_trad;
use std::cell::Cell;

/// `ObjectPickerSelection`.
#[derive(Clone, Copy)]
struct ObjectPickerSelection {
    /// `sel_class`: selected object class.
    class: ObjectClassID,
    /// `sel_type`: selected object type within the class.
    r#type: u16,
    /// `sel_view`: selected view of the object.
    view: u8,
}

/// `_object_gui`: settings of the object picker.
static OBJECT_GUI: GameState<ObjectPickerSelection> = GameState::new(ObjectPickerSelection {
    class: ObjectClassID::OBJECT_CLASS_BEGIN,
    r#type: 0,
    view: 0,
});

/// `_object_gui`.
#[expect(unsafe_code, reason = "loads the module's static")]
fn object_gui() -> ObjectPickerSelection {
    // SAFETY: The module's contract; the load takes no reference.
    unsafe { OBJECT_GUI.get().read() }
}

/// Change a member of `_object_gui`.
#[expect(unsafe_code, reason = "loads and stores the module's static")]
fn change_object_gui(change: impl FnOnce(&mut ObjectPickerSelection)) {
    let mut selection = object_gui();
    change(&mut selection);
    // SAFETY: The module's contract; the store takes no reference.
    unsafe { OBJECT_GUI.get().write(selection) };
}

/// `ObjectClass::Get(_object_gui.class)->GetSpec(_object_gui.r#type)`: the selected object.
fn selected_spec() -> Option<ObjectSpecRef> {
    let selection = object_gui();
    ObjectSpecRef::of_class(
        selection.class.to_underlying().into(),
        selection.r#type.into(),
    )
}

/// The width and the height of an object of a size, whose odd views are turned.
fn size_in_view(size: u8, view: u8) -> (u32, u32) {
    let turned = has_bit(view, 0);
    let width = gb(size.into(), if turned { 4 } else { 0 }, 4);
    let height = gb(size.into(), if turned { 0 } else { 4 }, 4);
    (width, height)
}

/// `ObjectPickerCallbacks`.
struct ObjectPickerCallbacks;

impl ObjectPickerCallbacks {
    /// The spec of a type, if it might be available at some point in the game.
    fn get_usable_spec(cls_id: i32, id: i32) -> Option<ObjectSpecRef> {
        ObjectSpecRef::of_class(cls_id, id).filter(|spec| spec.is_ever_available())
    }
}

impl PickerCallbacks for ObjectPickerCallbacks {
    fn picker(&self) -> &'static Picker {
        &OBJECT_PICKER
    }

    fn get_feature(&self) -> GrfSpecFeature {
        GrfSpecFeature::GSF_OBJECTS
    }

    fn get_class_tooltip(&self) -> StringID {
        STR_PICKER_OBJECT_CLASS_TOOLTIP
    }
    fn get_type_tooltip(&self) -> StringID {
        STR_PICKER_OBJECT_TYPE_TOOLTIP
    }

    fn is_active(&self) -> bool {
        (0..self.get_class_count()).any(|cls_id| {
            let mut types = 0..self.get_type_count(cls_id);
            types.any(|id| Self::get_usable_spec(cls_id, id).is_some())
        })
    }

    fn has_class_choice(&self) -> bool {
        (OBJECT_CLASS_ITEMS.has_class_choice)()
    }
    fn get_class_count(&self) -> i32 {
        (OBJECT_CLASS_ITEMS.get_class_count)()
    }

    fn get_selected_class(&self) -> i32 {
        object_gui().class.to_underlying().into()
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "GetClassIndex casts the int to an ObjectClassID"
    )]
    fn set_selected_class(&self, id: i32) {
        change_object_gui(|gui| gui.class = ObjectClassID::from_underlying(id as u16));
    }

    fn get_class_name(&self, id: i32) -> StringID {
        object_class_name(id).unwrap_or(StringID::INVALID_STRING_ID)
    }

    fn get_selected_type(&self) -> i32 {
        object_gui().r#type.into()
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "ObjectPickerSelection::sel_type is a uint16_t"
    )]
    fn set_selected_type(&self, id: i32) {
        change_object_gui(|gui| gui.r#type = id as u16);
    }

    fn get_type_count(&self, cls_id: i32) -> i32 {
        (OBJECT_CLASS_ITEMS.get_type_count)(cls_id)
    }
    fn get_picker_item(&self, cls_id: i32, id: i32) -> PickerItem {
        (OBJECT_CLASS_ITEMS.get_picker_item)(cls_id, id)
    }

    fn get_type_name(&self, cls_id: i32, id: i32) -> StringID {
        Self::get_usable_spec(cls_id, id).map_or(StringID::INVALID_STRING_ID, ObjectSpecRef::name)
    }

    fn get_type_badges(&self, cls_id: i32, id: i32) -> BadgeSpan {
        Self::get_usable_spec(cls_id, id).map_or(BadgeSpan::EMPTY, ObjectSpecRef::badges)
    }

    fn is_type_available(&self, cls_id: i32, id: i32) -> bool {
        let spec = ObjectSpecRef::of_class(cls_id, id);
        spec.expect("a listed type has a spec").is_available()
    }

    fn draw_type(&self, x: i32, y: i32, cls_id: i32, id: i32) {
        let spec = ObjectSpecRef::of_class(cls_id, id).expect("a listed type has a spec");
        // Only an object of a NewGRF is drawn in its view.
        let view = object_gui().view.min(spec.views().wrapping_sub(1));
        draw_object_in_gui(x, y, spec, view);
    }

    fn used_items(&self) -> PickerItems {
        let picked = iterate_own_object_specs().filter(|spec| {
            spec.class_index() != ObjectClassID::INVALID_OBJECT_CLASS && spec.is_ever_available()
        });
        picked.map(ObjectSpecRef::picker_item).collect()
    }

    fn update_saved_items(&self, src: &PickerItems) -> PickerItems {
        (OBJECT_CLASS_ITEMS.update_saved_items)(src)
    }
}

/// `BuildObjectWindow`: the window used for building objects.
struct BuildObjectWindow {
    picker: PickerWindow,
    _timers: PickerTimers<Self>,
    /// The height of the info box.
    info_height: Cell<i32>,
}

impl HasPicker for BuildObjectWindow {
    fn picker(&self) -> &PickerWindow {
        &self.picker
    }
}

impl BuildObjectWindow {
    /// The constructor.
    fn open(window_number: WindowNumber) -> WindowRef {
        new_window(
            &BUILD_OBJECT_DESC,
            |w| Self {
                picker: PickerWindow::new(&ObjectPickerCallbacks),
                _timers: PickerTimers::new(w),
                info_height: Cell::new(1),
            },
            |this, w| {
                reset_object_to_place();
                this.picker.construct_window::<Self>(w, window_number);
            },
        )
    }

    /// `UpdateSelectSize`.
    fn update_select_size(w: WindowRef, spec: Option<ObjectSpecRef>) {
        let Some(spec) = spec else {
            set_tile_select_size(1, 1);
            reset_object_to_place();
            return;
        };

        Self::limit_view(spec);
        let mode = HighLightStyle::HT_RECT.with(HighLightStyle::HT_DIAGONAL);
        set_object_to_place_wnd(SPR_CURSOR_TRANSMITTER, PAL_NONE, mode, w);
        let (width, height) = size_in_view(spec.size(), object_gui().view);
        set_tile_select_size(width.cast_signed(), height.cast_signed());
        w.re_init(0, 0, false);
    }

    /// `_object_gui.sel_view = std::min<int>(_object_gui.sel_view, spec->views - 1)`.
    fn limit_view(spec: ObjectSpecRef) {
        let last = spec.views().wrapping_sub(1);
        change_object_gui(|gui| gui.view = gui.view.min(last));
    }

    /// `UpdateButtons`: update buttons to show the selection, the object `spec`, to the user.
    fn update_buttons(w: WindowRef, spec: Option<ObjectSpecRef>) {
        matrix_widget(w, WID_BO_OBJECT_MATRIX).set_clicked(object_gui().view.into());
        Self::update_select_size(w, spec);
        w.set_dirty();
    }

    /// The extra message of the object for the GUI, if it has one.
    fn get_fund_more_text(spec: ObjectSpecRef) -> Option<Vec<u8>> {
        if !spec.callback_mask().test(ObjectCallbackMask::FundMoreText) {
            return None;
        }
        // `std::array<int32_t, 16> regs100`, which the original leaves uninitialised.
        let mut regs100 = [0; 16];
        let callback = CallbackID::CBID_OBJECT_FUND_MORE_TEXT;
        let callback_res = spec.callback_in_gui(callback, object_gui().view, &mut regs100);
        if callback_res == CALLBACK_FAILED || callback_res == 0x400 {
            return None;
        }
        if callback_res == 0x40F {
            let string = GRFStringID::from_base(regs100[0].cast_unsigned());
            let grffile = spec.grf_file();
            return Some(get_grf_string_with_text_stack(
                grffile,
                string,
                &regs100[1..],
            ));
        }
        if callback_res > 0x400 {
            error_unknown_callback_result(spec.grfid(), callback, callback_res);
            return None;
        }
        let string = GRFStringID::GRFSTR_MISC_GRF_TEXT + u32::from(callback_res);
        Some(get_grf_string_with_text_stack(
            spec.grf_file(),
            string,
            &regs100,
        ))
    }

    /// Draw the badges and the extra message of the selected object, and make the box for them higher
    /// if it is too small.
    fn draw_info(&self, w: WindowRef, r: Rect) {
        let Some(spec) = selected_spec() else {
            return;
        };

        let mut tr = r;
        let bottom = tr.bottom;
        /* Use all the available space past the rect, so that we can enlarge the window if needed. */
        tr.bottom = i16::MAX.into();
        tr.top = draw_badge_name_list(tr, spec.badges());

        /* Get the extra message for the GUI */
        let str = Self::get_fund_more_text(spec);
        if let Some(str) = str.filter(|str| !str.is_empty()) {
            let style = TextStyle {
                colour: TextColour::TC_ORANGE,
                ..TextStyle::DEFAULT
            };
            tr.top = draw_string_multi_line(tr, &str, style);
        }

        if tr.top > bottom {
            self.info_height
                .set(self.info_height.get() + tr.top - bottom);
            w.re_init(0, 0, false);
        }
    }

    /// `BuildObjectGlobalHotkeys`: handler for global hotkeys of the window. Returns `ES_HANDLED` if
    /// hotkey was accepted.
    extern "C" fn build_object_global_hotkeys(hotkey: i32) -> EventState {
        if game_mode() == GameMode::GM_MENU {
            return EventState::ES_NOT_HANDLED;
        }
        show_build_object_picker().map_or(EventState::ES_NOT_HANDLED, |w| w.on_hotkey(hotkey))
    }
}

/// `BuildObjectWindow::hotkeys`.
static BUILD_OBJECT_HOTKEYS: HotkeyList = HotkeyList::new(
    "buildobject",
    &[Hotkey::new(
        &[b'F' as u16],
        "focus_filter_box",
        PCWHK_FOCUS_FILTER_BOX,
    )],
    Some(BuildObjectWindow::build_object_global_hotkeys),
);

impl WindowHandler for BuildObjectWindow {
    fn get_widget_string(&self, _w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        if widget == WID_BO_OBJECT_SIZE {
            let size = selected_spec().map_or(0, ObjectSpecRef::size);
            let (width, height) = size_in_view(size, object_gui().view);
            return get_string(
                STR_OBJECT_BUILD_SIZE,
                [Integer(width.into()), Integer(height.into())],
            );
        }

        self.picker.get_widget_string(widget, stringid)
    }

    fn on_init(&self, w: WindowRef) {
        matrix_widget(w, WID_BO_OBJECT_MATRIX).set_count(4);
        self.picker.on_init(w);
    }

    fn close(&self, w: WindowRef, data: i32) {
        self.picker.close(w, data);
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        match widget {
            WID_BO_OBJECT_SIZE => {
                /* We do not want the window to resize when selecting objects; better clip texts */
                size.size.width = 0;
            }

            WID_BO_OBJECT_MATRIX => {
                /* Get the right amount of buttons based on the current spec. */
                if let Some(spec) = selected_spec() {
                    if spec.views() >= 2 {
                        size.size.width = size.size.width.wrapping_add(size.resize.width);
                    }
                    if spec.views() >= 4 {
                        size.size.height = size.size.height.wrapping_add(size.resize.height);
                    }
                }
                size.resize.width = 0;
                size.resize.height = 0;
            }

            WID_BO_OBJECT_SPRITE => {
                /* Get the right amount of buttons based on the current spec. */
                let dimensions = widget_dimensions();
                let fullbevel = dimensions.fullbevel;
                let mut width = scale_gui_trad(PREVIEW_WIDTH)
                    .cast_unsigned()
                    .wrapping_add(fullbevel.horizontal());
                let mut height = scale_gui_trad(PREVIEW_HEIGHT)
                    .cast_unsigned()
                    .wrapping_add(fullbevel.vertical());
                if let Some(spec) = selected_spec() {
                    if spec.views() <= 1 {
                        width = width
                            .wrapping_mul(2)
                            .wrapping_add_signed(dimensions.hsep_normal);
                    }
                    if spec.views() <= 2 {
                        height = height
                            .wrapping_mul(2)
                            .wrapping_add_signed(dimensions.vsep_normal);
                    }
                }
                size.size.width = width;
                size.size.height = height;
            }

            WID_BO_INFO => {
                let step = u32::from(!self.picker.has_class_picker());
                size.size.height = self.info_height.get().cast_unsigned();
                size.fill.height = step;
                size.resize.height = step;
            }

            _ => self.picker.update_widget_size(widget, size),
        }
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        match widget {
            WID_BO_OBJECT_SPRITE => {
                let Some(spec) = selected_spec() else {
                    return;
                };

                let element = current_matrix_element(w, widget);
                /* Set up a clipping area for the preview. */
                let ir = r.shrink(widget_dimensions().bevel);
                draw_clipped_to(ir, || {
                    let x = (ir.width() - scale_sprite_trad(PREVIEW_WIDTH)) / 2
                        + scale_sprite_trad(PREVIEW_LEFT);
                    let y = i32::midpoint(ir.height(), scale_sprite_trad(PREVIEW_HEIGHT))
                        - scale_sprite_trad(PREVIEW_BOTTOM);

                    draw_object_in_gui(x, y, spec, view_of(element));
                });
            }

            WID_BO_INFO => self.draw_info(w, r),

            _ => self.picker.draw_widget(w, r, widget),
        }
    }

    fn on_dropdown_select(&self, w: WindowRef, widget: WidgetID, index: i32, click_result: i32) {
        self.picker
            .on_dropdown_select(w, widget, index, click_result);
    }

    fn on_resize(&self, w: WindowRef) {
        self.picker.on_resize(w);
    }

    fn on_hotkey(&self, w: WindowRef, hotkey: i32) -> EventState {
        self.picker.on_hotkey(w, hotkey)
    }

    fn on_editbox_changed(&self, w: WindowRef, widget: WidgetID) {
        self.picker.on_editbox_changed(w, widget);
    }

    fn on_invalidate_data(&self, w: WindowRef, data: i32, gui_scope: bool) {
        self.picker.on_invalidate_data(w, data, gui_scope);

        if !gui_scope {
            return;
        }

        if picker_invalidations(data).test(PickerInvalidation::Position) {
            let spec = selected_spec().expect("the picker selects an object of the class");
            Self::limit_view(spec);
            Self::update_buttons(w, Some(spec));
        }
    }

    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, _click_count: i32) {
        if widget == WID_BO_OBJECT_SPRITE {
            if object_gui().r#type != u16::MAX {
                let element = current_matrix_element(w, widget);
                change_object_gui(|gui| gui.view = view_of(element));
                invalidate_picker_data(
                    w,
                    PickerInvalidations::from_element(PickerInvalidation::Position),
                );
                snd_click_beep();
            }
        } else {
            self.picker.on_click(w, pt, widget);
        }
    }

    fn on_place_object(&self, _w: WindowRef, _pt: Point, tile: TileIndex) {
        let spec = selected_spec().expect("the tool places the selected object");

        if spec.size() == OBJECT_SIZE_1X1 {
            vp_start_place_sizing(
                tile,
                ViewportPlaceMethod::VPM_X_AND_Y,
                ViewportDragDropSelectionProcess::DDSP_BUILD_OBJECT,
            );
        } else {
            CmdBuildObject {
                tile,
                r#type: spec.index(),
                view: object_gui().view,
            }
            .post(
                STR_ERROR_CAN_T_BUILD_OBJECT,
                CommandCallback::CcPlaySound_CONSTRUCTION_OTHER,
            );
        }
    }

    fn on_place_drag(
        &self,
        _w: WindowRef,
        select_method: ViewportPlaceMethod,
        _select_proc: ViewportDragDropSelectionProcess,
        pt: Point,
    ) {
        vp_select_tiles_with_method(pt.x, pt.y, select_method);
    }

    fn on_place_mouse_up(
        &self,
        _w: WindowRef,
        _select_method: ViewportPlaceMethod,
        select_proc: ViewportDragDropSelectionProcess,
        pt: Point,
        start_tile: TileIndex,
        mut end_tile: TileIndex,
    ) {
        if pt.x == -1 {
            return;
        }

        native_assert!(select_proc == ViewportDragDropSelectionProcess::DDSP_BUILD_OBJECT);

        if !settings_game().construction.freeform_edges.get() {
            /* When end_tile is MP_VOID, the error tile will not be visible to the
             * user. This happens when terraforming at the southern border. */
            let map = shared().map();
            if map.tile_x(end_tile) == map.max_x() {
                end_tile += map.diff(-1, 0);
            }
            if map.tile_y(end_tile) == shared().map_max_y() {
                end_tile += map.diff(0, -1);
            }
        }
        let spec = selected_spec().expect("the tool places the selected object");
        CmdBuildObjectArea {
            tile: end_tile,
            start_tile,
            r#type: spec.index(),
            view: object_gui().view,
            diagonal: ctrl_pressed(),
        }
        .post(
            STR_ERROR_CAN_T_BUILD_OBJECT,
            CommandCallback::CcPlaySound_CONSTRUCTION_OTHER,
        );
    }

    fn on_place_object_abort(&self, w: WindowRef) {
        Self::update_buttons(w, None);
    }
}

/// The view that an element of the matrix shows, one of four.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the original stores or passes the int element as a uint8_t"
)]
const fn view_of(element: i32) -> u8 {
    element as u8
}

/// `WidgetDimensions::unscaled.vsep_picker`, as `SetPIP` takes it.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's conversion of the distance to uint8_t"
)]
const VSEP_PICKER: u8 = WidgetDimensions::UNSCALED.vsep_picker as u8;

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_BUILD_OBJECT_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_DARK_GREEN),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_DARK_GREEN), set_string_tip(STR_OBJECT_BUILD_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_DARK_GREEN),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_DARK_GREEN),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_DARK_GREEN),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        ncontainer(WidgetType::NWID_VERTICAL),
            nwidget_function(|| Some(make_picker_class_widgets())),
            nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN),
                ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, VSEP_PICKER, 0), set_padding_rect(WidgetDimensions::UNSCALED.picker),
                    nwidget(WidgetType::WWT_LABEL, Colours::INVALID_COLOUR), set_string_tip(STR_STATION_BUILD_ORIENTATION, STR_NULL), set_fill(1, 0),
                    ncontainer(WidgetType::NWID_HORIZONTAL), set_pip_ratio(1, 0, 1),
                        nwidget_id(WidgetType::NWID_MATRIX, Colours::COLOUR_DARK_GREEN, WID_BO_OBJECT_MATRIX), set_pip(0, 2, 0),
                            nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_BO_OBJECT_SPRITE), set_tool_tip(STR_OBJECT_BUILD_PREVIEW_TOOLTIP), end_container(),
                            end_container(),
                        end_container(),
                        nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_BO_OBJECT_SIZE), set_alignment(StringAlignment::SA_CENTER),
                        nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_BO_INFO), set_fill(1, 0), set_resize(1, 0),
                    end_container(),
                end_container(),
            end_container(),
        nwidget_function(|| Some(make_picker_type_widgets())),
    end_container(),
];

/// `_build_object_desc`.
pub(crate) static BUILD_OBJECT_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "build_object",
    (0, 0),
    WindowClass::WC_BUILD_OBJECT,
    WindowClass::WC_BUILD_TOOLBAR,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Construction),
    NESTED_BUILD_OBJECT_WIDGETS,
)
.with_hotkeys(&BUILD_OBJECT_HOTKEYS);

/// `ShowBuildObjectPicker`: show our object picker. Returns the window, unless it was open already.
pub(crate) fn show_build_object_picker() -> Option<WindowRef> {
    /* Don't show the place object button when there are no objects to place. */
    if ObjectPickerCallbacks.is_active() {
        let number = WindowNumber::from_base(0);
        return allocate_window_desc_front(&BUILD_OBJECT_DESC, number, BuildObjectWindow::open);
    }
    None
}

/// `ShowBuildObjectPicker`, for the landscaping toolbars, which are C++ (#1514).
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_show_build_object_picker() {
    show_build_object_picker();
}

/// `InitializeObjectGui`: reset all data of the object GUI.
pub(crate) fn initialize_object_gui() {
    change_object_gui(|gui| gui.class = ObjectClassID::OBJECT_CLASS_BEGIN);
}
