//! Everything in the window.
pub mod captions;
pub mod color;
pub mod curves;
pub mod deliver;
pub mod desk;
pub mod dialogs;
pub mod dock;
pub mod draw;
pub mod effects;
pub mod icons;
pub mod inspector;
pub mod jobs;
pub mod kit;
pub mod layers;
pub mod library;
pub mod masks;
pub mod nodes;
pub mod perf;
pub mod plugins;
pub mod record;
pub mod shell;
pub mod sound;
pub mod timeline;
pub mod typing;
pub mod viewer;
pub mod windows;

/// What every panel needs. Names that egui and the project share are settled here: `Id` is the project's.
pub mod pre {
    pub use super::kit::*;
    pub use crate::anim::{Dot, Spot, Way};
    pub use crate::app::*;
    pub use crate::model::*;
    pub use crate::ops::{Edge, Place};
    pub use crate::suite;
    pub use crate::time::{length, timecode};
    pub use eframe::egui::{
        self, Align, Align2, Button, Color32, ComboBox, Context, CursorIcon, FontId, Frame, Key as Press, Label, Layout, Margin, Mesh,
        Painter, PointerButton, Pos2, Rect, Response, RichText, Role, ScrollArea, Sense, Shape, Stroke, StrokeKind, TextEdit,
        TextStyle as Font, Ui, UiBuilder, Vec2, WidgetInfo, WidgetText, pos2, vec2,
    };
    pub use std::sync::Arc;
}
