/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Descriptor traversal only; all polymorphic widget operations run after return.
//!
//! The handle contract of the exports: a handle is a live engine from one of the create
//! exports, accessed by one call at a time, and destroyed once.

use crate::widget_type::WidgetType;

/// `IsAttributeWidgetPartType`: test an `NWidgetPart`'s type.
pub(crate) fn is_attribute_widget_part_type(kind: WidgetType) -> bool {
    kind > WidgetType::WPT_ATTRIBUTE_BEGIN && kind < WidgetType::WPT_ATTRIBUTE_END
}

/// `IsContainerWidgetType`: whether this widget type contains child widgets.
pub(crate) fn is_container_widget_type(kind: WidgetType) -> bool {
    matches!(
        kind,
        WidgetType::NWID_HORIZONTAL
            | WidgetType::NWID_HORIZONTAL_LTR
            | WidgetType::NWID_VERTICAL
            | WidgetType::NWID_MATRIX
            | WidgetType::WWT_PANEL
            | WidgetType::WWT_FRAME
            | WidgetType::WWT_INSET
            | WidgetType::NWID_SELECTION
            | WidgetType::NWID_LAYER
    )
}

/// Widget-only instruction pinned by `widget_parser_ffi.h`.
#[repr(C)]
#[derive(Default)]
pub struct Action {
    /// Borrowed descriptor offset, never a pointer into a C++ union.
    pub part: u64,
    /// Stable C++ owner slot.
    pub slot: u64,
    /// Attachment source slot.
    pub other: u64,
    /// Operation selector.
    pub kind: u8,
}

/// Internal typed form of the native `OpenTTDRustWidgetOperation` tag.
#[derive(Clone, Copy)]
struct WidgetOperation(u8);
const DONE: WidgetOperation = WidgetOperation(0);
const CHECK_NONNULL: WidgetOperation = WidgetOperation(1);
const CREATE_VERTICAL: WidgetOperation = WidgetOperation(2);
const OBSERVE_PARENT: WidgetOperation = WidgetOperation(3);
const READ_PART: WidgetOperation = WidgetOperation(4);
const CREATE_NODE: WidgetOperation = WidgetOperation(5);
const APPLY_ATTRIBUTE: WidgetOperation = WidgetOperation(6);
const OBSERVE_TYPE: WidgetOperation = WidgetOperation(7);
const ADD_CONTAINER: WidgetOperation = WidgetOperation(8);
const ADD_BACKGROUND: WidgetOperation = WidgetOperation(9);
const ASSIGN_PARENT: WidgetOperation = WidgetOperation(10);
const RELEASE: WidgetOperation = WidgetOperation(11);
const ASSERT_END: WidgetOperation = WidgetOperation(12);
const ERROR_ATTRIBUTE: WidgetOperation = WidgetOperation(13);
const ERROR_TRAILING: WidgetOperation = WidgetOperation(14);
const ASSERT_FIRST: WidgetOperation = WidgetOperation(15);
const OBSERVE_HORIZONTAL: WidgetOperation = WidgetOperation(16);
const QUERY_CAPTION: WidgetOperation = WidgetOperation(17);
const QUERY_SHADE: WidgetOperation = WidgetOperation(18);
const CREATE_SHADE: WidgetOperation = WidgetOperation(19);
const WRITE_SHADE: WidgetOperation = WidgetOperation(20);

/// Where a frame's walk stands: entering a node and reading its attributes, or completing it.
#[derive(Clone, Copy)]
enum Stage {
    Entry(EntryStage),
    Completion(CompletionStage),
}

/// The stages of entering a node, which `begin_node` advances.
#[derive(Clone, Copy)]
enum EntryStage {
    Enter,
    Parent,
    Loop,
    Node,
    Created,
    NullChild,
    Attributes,
    AttributeType,
    AttributeApplied,
}

/// The stages of completing a node, which `finish_node` advances.
#[derive(Clone, Copy)]
enum CompletionStage {
    Descend,
    ObjectType,
    ChildFinished,
    Attach,
    ContainerAdded,
    BackgroundAdded,
    Assigned,
    Return,
    EndChecked,
}

// Capability bits returned by the native pull-parser protocol.
const PARENT_CONTAINER: u8 = 2;
const PARENT_BACKGROUND: u8 = 4;

struct Frame {
    slot: u64,
    child: u64,
    capabilities: u8,
    fill: bool,
    stage: Stage,
}

#[derive(Clone, Copy)]
enum Role {
    Main,
    First,
    Body,
    ShadeBody,
}

#[derive(Clone, Copy)]
enum Control {
    Init,
    InitialChecked,
    DefaultMade,
    Walk,
    Parsed,
    FirstAsserted,
    HorizontalObserved,
    RootMade,
    FirstAdded,
    FirstReleased,
    CaptionChecked,
    ShadeChecked,
    ShadeMade,
    ShadeWritten,
    BodyMade,
    BodyAdded,
    BodyReleased,
    ShadeAdded,
    ShadeReleased,
    Done,
}

pub struct Engine {
    length: u64,
    position: u64,
    next_slot: u64,
    root: u64,
    shade: u64,
    body: u64,
    horizontal: bool,
    trailing_check: bool,
    role: Role,
    control: Control,
    frames: Vec<Frame>,
}

impl Engine {
    /// The engine of a tree of `length` parts.
    pub fn new(length: u64, trailing_check: bool) -> Self {
        Self {
            length,
            position: 0,
            next_slot: 1,
            root: 0,
            shade: 0,
            body: 0,
            horizontal: false,
            trailing_check,
            role: Role::Main,
            control: Control::Init,
            frames: Vec::new(),
        }
    }

    /// The engine of a window's tree of `length` parts, whose first widget [`Engine::advance`]
    /// reads apart from the body.
    pub fn new_window(length: u64, trailing_check: bool) -> Self {
        Self {
            length,
            position: 0,
            next_slot: 1,
            root: 0,
            shade: 0,
            body: 0,
            horizontal: false,
            trailing_check,
            role: Role::First,
            control: Control::Init,
            frames: Vec::new(),
        }
    }

    fn action(&self, kind: WidgetOperation, slot: u64, other: u64) -> Action {
        Action {
            part: self.position,
            slot,
            other,
            kind: kind.0,
        }
    }

    fn allocate_slot(&mut self) -> u64 {
        let slot = self.next_slot;
        self.next_slot = slot
            .checked_add(1)
            .expect("representable widget owner slot");
        slot
    }

    fn start_tree(&mut self, slot: u64) {
        self.control = Control::Walk;
        self.frames.push(Frame {
            slot,
            child: 0,
            capabilities: 0,
            fill: false,
            stage: Stage::Entry(EntryStage::Enter),
        });
    }

    fn finish_tree(&mut self) {
        self.frames.pop().expect("live parser frame");
        if self.frames.is_empty() {
            self.control = Control::Parsed;
        }
    }

    fn finish_body(&mut self) -> Option<Action> {
        if self.trailing_check && self.position != self.length {
            return Some(self.action(ERROR_TRAILING, 0, 0));
        }
        if matches!(self.role, Role::ShadeBody) {
            self.control = Control::BodyAdded;
            Some(self.action(ADD_CONTAINER, self.shade, self.body))
        } else {
            self.control = Control::Done;
            None
        }
    }

    /// Load the remaining parts into root.
    fn start_body(&mut self) {
        self.role = Role::Body;
        self.start_tree(self.root);
    }

    fn compose(&mut self, response: u8) -> Option<Action> {
        match self.control {
            Control::Init if matches!(self.role, Role::Main) => {
                self.control = Control::InitialChecked;
                return Some(self.action(CHECK_NONNULL, 0, 0));
            }
            Control::InitialChecked if response == 0 => {
                self.control = Control::DefaultMade;
                return Some(self.action(CREATE_VERTICAL, 0, 0));
            }
            // MakeWindowNWidgetTree reads the first widget recursively from the array.
            Control::Init | Control::InitialChecked | Control::DefaultMade => self.start_tree(0),
            Control::Parsed if !matches!(self.role, Role::First) => return self.finish_body(),
            Control::Parsed => {
                self.control = Control::FirstAsserted;
                return Some(self.action(ASSERT_FIRST, 0, 0));
            }
            Control::FirstAsserted => {
                self.control = Control::HorizontalObserved;
                return Some(self.action(OBSERVE_HORIZONTAL, 0, 0));
            }
            Control::HorizontalObserved => {
                self.horizontal = response != 0;
                self.root = self.allocate_slot();
                self.control = Control::RootMade;
                return Some(self.action(CREATE_VERTICAL, self.root, 0));
            }
            Control::RootMade => {
                self.control = Control::FirstAdded;
                return Some(self.action(ADD_CONTAINER, self.root, 0));
            }
            Control::FirstAdded => {
                self.control = Control::FirstReleased;
                return Some(self.action(RELEASE, 0, 0));
            }
            // There is no body at all.
            Control::FirstReleased if self.position == self.length => self.control = Control::Done,
            Control::FirstReleased if self.horizontal => {
                self.control = Control::CaptionChecked;
                return Some(self.action(QUERY_CAPTION, 0, 0));
            }
            Control::CaptionChecked if response != 0 => {
                self.control = Control::ShadeChecked;
                return Some(self.action(QUERY_SHADE, 0, 0));
            }
            Control::ShadeChecked if response != 0 => {
                /* If the first widget has a title bar and a shade box, silently add a shade selection widget in the tree. */
                self.shade = self.allocate_slot();
                self.control = Control::ShadeMade;
                return Some(self.action(CREATE_SHADE, self.shade, 0));
            }
            Control::FirstReleased | Control::CaptionChecked | Control::ShadeChecked => {
                self.start_body();
            }
            Control::ShadeMade => {
                self.control = Control::ShadeWritten;
                return Some(self.action(WRITE_SHADE, self.shade, 0));
            }
            Control::ShadeWritten => {
                self.body = self.allocate_slot();
                self.control = Control::BodyMade;
                return Some(self.action(CREATE_VERTICAL, self.body, 0));
            }
            Control::BodyMade => {
                /* Load the remaining parts into the shade stack. */
                self.role = Role::ShadeBody;
                self.start_tree(self.body);
            }
            Control::BodyAdded => {
                self.control = Control::BodyReleased;
                return Some(self.action(RELEASE, self.body, 0));
            }
            Control::BodyReleased => {
                self.control = Control::ShadeAdded;
                return Some(self.action(ADD_CONTAINER, self.root, self.shade));
            }
            Control::ShadeAdded => {
                self.control = Control::ShadeReleased;
                return Some(self.action(RELEASE, self.shade, 0));
            }
            Control::ShadeReleased => self.control = Control::Done,
            Control::Done => return Some(self.action(DONE, self.root, 0)),
            Control::Walk => {}
        }
        None
    }

    fn begin_node(&mut self, top: usize, stage: EntryStage, response: u8) -> Option<Action> {
        let slot = self.frames[top].slot;
        match stage {
            EntryStage::Enter => {
                self.frames[top].stage = Stage::Entry(EntryStage::Parent);
                return Some(self.action(OBSERVE_PARENT, slot, 0));
            }
            EntryStage::Parent => {
                /* If parent is null, only the first widget is read and returned.
                 * Otherwise it is a container or background, and parts are added as much as possible. */
                self.frames[top].capabilities = response;
                self.frames[top].stage = Stage::Entry(EntryStage::Loop);
            }
            EntryStage::Loop if self.position == self.length => self.finish_tree(),
            EntryStage::Loop => {
                self.frames[top].stage = Stage::Entry(EntryStage::Node);
                return Some(self.action(READ_PART, slot, 0));
            }
            EntryStage::Node
                if is_attribute_widget_part_type(WidgetType::from_underlying(response)) =>
            {
                return Some(self.action(ERROR_ATTRIBUTE, slot, 0));
            }
            EntryStage::Node
                if WidgetType::from_underlying(response) == WidgetType::WPT_ENDCONTAINER =>
            {
                self.frames[top].stage = Stage::Completion(CompletionStage::EndChecked);
                return Some(self.action(ASSERT_END, slot, 0));
            }
            EntryStage::Node => {
                self.frames[top].fill =
                    is_container_widget_type(WidgetType::from_underlying(response));
                let child = self.allocate_slot();
                self.frames[top].child = child;
                self.frames[top].stage = Stage::Entry(EntryStage::Created);
                return Some(self.action(CREATE_NODE, child, 0));
            }
            EntryStage::Created if response == 0 => {
                self.frames[top].stage = Stage::Entry(EntryStage::NullChild);
                return Some(self.action(RELEASE, self.frames[top].child, 0));
            }
            EntryStage::Created | EntryStage::AttributeApplied => {
                self.position += 1;
                self.frames[top].stage = Stage::Entry(EntryStage::Attributes);
            }
            /* Break out of loop when end reached. */
            EntryStage::NullChild => {
                self.frames[top].stage = Stage::Completion(CompletionStage::EndChecked);
                return Some(self.action(ASSERT_END, slot, 0));
            }
            /* Once a widget is created, we're now looking for attributes. */
            EntryStage::Attributes if self.position == self.length => {
                self.frames[top].stage = Stage::Completion(CompletionStage::Descend);
            }
            EntryStage::Attributes => {
                self.frames[top].stage = Stage::Entry(EntryStage::AttributeType);
                return Some(self.action(READ_PART, slot, 0));
            }
            EntryStage::AttributeType
                if is_attribute_widget_part_type(WidgetType::from_underlying(response)) =>
            {
                self.frames[top].stage = Stage::Entry(EntryStage::AttributeApplied);
                return Some(self.action(APPLY_ATTRIBUTE, self.frames[top].child, 0));
            }
            EntryStage::AttributeType => {
                self.frames[top].stage = Stage::Completion(CompletionStage::Descend);
            }
        }
        None
    }

    fn finish_node(&mut self, top: usize, stage: CompletionStage, response: u8) -> Option<Action> {
        let slot = self.frames[top].slot;
        let child = self.frames[top].child;
        let capabilities = self.frames[top].capabilities;
        match stage {
            CompletionStage::Descend if self.frames[top].fill => {
                self.frames[top].stage = Stage::Completion(CompletionStage::ObjectType);
                return Some(self.action(OBSERVE_TYPE, child, 0));
            }
            /* If sub-widget is a container, recursively fill that container. */
            CompletionStage::ObjectType
                if is_container_widget_type(WidgetType::from_underlying(response)) =>
            {
                self.frames[top].stage = Stage::Completion(CompletionStage::ChildFinished);
                self.start_tree(child);
            }
            CompletionStage::Descend
            | CompletionStage::ObjectType
            | CompletionStage::ChildFinished => {
                self.frames[top].stage = Stage::Completion(CompletionStage::Attach);
            }
            /* Add sub_widget to parent container if available, otherwise return the widget to the caller. */
            CompletionStage::Attach => {
                self.frames[top].stage = Stage::Completion(CompletionStage::ContainerAdded);
                if capabilities & PARENT_CONTAINER != 0 {
                    return Some(self.action(ADD_CONTAINER, slot, child));
                }
            }
            CompletionStage::ContainerAdded => {
                self.frames[top].stage = Stage::Completion(CompletionStage::BackgroundAdded);
                if capabilities & PARENT_BACKGROUND != 0 {
                    return Some(self.action(ADD_BACKGROUND, slot, child));
                }
            }
            CompletionStage::BackgroundAdded
                if capabilities & (PARENT_CONTAINER | PARENT_BACKGROUND) == 0 =>
            {
                self.frames[top].stage = Stage::Completion(CompletionStage::Assigned);
                return Some(self.action(ASSIGN_PARENT, slot, child));
            }
            CompletionStage::BackgroundAdded => {
                self.frames[top].stage = Stage::Entry(EntryStage::Loop);
                return Some(self.action(RELEASE, child, 0));
            }
            CompletionStage::Assigned => {
                self.frames[top].stage = Stage::Completion(CompletionStage::Return);
                return Some(self.action(RELEASE, child, 0));
            }
            CompletionStage::Return => self.finish_tree(),
            CompletionStage::EndChecked => {
                // The end-container part is also used.
                self.position += 1;
                self.finish_tree();
            }
        }
        None
    }

    pub fn advance(&mut self, response: u8) -> Action {
        loop {
            if let Some(action) = self.compose(response) {
                return action;
            }
            if !matches!(self.control, Control::Walk) {
                continue;
            }
            let top = self.frames.len() - 1;
            let action = match self.frames[top].stage {
                Stage::Entry(stage) => self.begin_node(top, stage, response),
                Stage::Completion(stage) => self.finish_node(top, stage, response),
            };
            if let Some(action) = action {
                return action;
            }
        }
    }
}

/// `IsAttributeWidgetPartType` (bit 0) and `IsContainerWidgetType` (bit 1) for C++, on the raw
/// part tag.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "an export")]
pub extern "C" fn openttd_rust_widget_part_classify(kind: u8) -> u8 {
    u8::from(is_attribute_widget_part_type(WidgetType::from_underlying(
        kind,
    ))) | (u8::from(is_container_widget_type(WidgetType::from_underlying(kind))) << 1)
}

/// `MakeNWidgets`' engine for C++. `trailing_check` is the C++ `WITH_ASSERT` policy, 0 or 1.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "an export")]
pub extern "C" fn openttd_rust_widget_parser_create(
    length: u64,
    trailing_check: u8,
) -> *mut std::ffi::c_void {
    Box::into_raw(Box::new(Engine::new(length, trailing_check != 0))).cast()
}

/// `MakeWindowNWidgetTree`'s engine for C++. `trailing_check` is the C++ `WITH_ASSERT` policy,
/// 0 or 1.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "an export")]
pub extern "C" fn openttd_rust_widget_parser_create_window(
    length: u64,
    trailing_check: u8,
) -> *mut std::ffi::c_void {
    Box::into_raw(Box::new(Engine::new_window(length, trailing_check != 0))).cast()
}

/// The next action of the traversal, for C++ to run after this returns. `response` is the
/// previous action's scalar result (`widget_parser_ffi.h`).
///
/// # Safety
/// `handle` meets the module's handle contract.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "an export that borrows its handle")]
pub unsafe extern "C" fn openttd_rust_widget_parser_advance(
    handle: *mut std::ffi::c_void,
    response: u8,
) -> Action {
    // SAFETY: The handle contract of this function.
    unsafe { &mut *handle.cast::<Engine>() }.advance(response)
}

/// Destroy an engine, for C++, without running a pending construction or cleanup.
///
/// # Safety
/// `handle` meets the module's handle contract, and this destroys it.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "an export that takes back its handle")]
pub unsafe extern "C" fn openttd_rust_widget_parser_destroy(handle: *mut std::ffi::c_void) {
    // SAFETY: The handle contract of this function.
    drop(unsafe { Box::from_raw(handle.cast::<Engine>()) });
}
