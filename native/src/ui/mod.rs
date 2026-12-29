//! Everything in the window.
pub mod captions;
pub mod color;
pub mod deliver;
pub mod dialogs;
pub mod icons;
pub mod inspector;
pub mod kit;
pub mod library;
pub mod masks;
pub mod perf;
pub mod record;
pub mod shell;
pub mod sound;
pub mod timeline;
pub mod viewer;

/// What every panel needs. Names that egui and the project share are settled here: `Id` is the project's.
pub mod pre {
    pub use super::kit::*;
    pub use crate::app::*;
    pub use crate::model::*;
    pub use crate::ops::{Edge, Place};
    pub use crate::time::{length, timecode};
    pub use eframe::egui::{
        self, Align, Align2, Button, Color32, ComboBox, Context, CornerRadius, CursorIcon, DragValue, FontId, Frame, Key as Press, Label, Layout,
        Margin, Mesh, Painter, PointerButton, Pos2, Rect, Response, RichText, ScrollArea, Sense, Shape, Stroke, StrokeKind, TextEdit,
        TextStyle as Font, TextureId, Ui, UiBuilder, Vec2, WidgetInfo, WidgetText, WidgetType, lerp, pos2, vec2,
    };
    pub use std::sync::Arc;
}
