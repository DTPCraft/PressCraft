//! Which menu commands can be used with what's chosen right now: the others are dimmed in every
//! menu (the menu bar, the system's and the Lienzo's context menu), in every mode.

use crate::app::App;
use crate::menus::{Action, MItem};
use crate::model::*;

/// What the selection is made of (counted once per menu).
#[derive(Default)]
pub(crate) struct SelInfo {
    count: usize,
    shapes: usize,
    texts: usize,
    paths: usize,
    groups: usize,
    compound: bool,
    clipped: bool,
    frames: bool,
    repeats: bool,
    pixels: bool,
}

impl App {
    fn sel_info(&self) -> Option<SelInfo> {
        let tab = self.tab()?;
        let mut s = SelInfo::default();
        for n in tab.selected() {
            s.count += 1;
            match &n.kind {
                Kind::Shape(sd) => {
                    s.shapes += 1;
                    if let Geom::Path(p) = &sd.geom {
                        s.paths += 1;
                        s.compound |= p.subs.len() > 1;
                    }
                    s.frames |= sd.frame;
                    s.clipped |= !n.children.is_empty();
                }
                Kind::Text(_) => s.texts += 1,
                Kind::Group => s.groups += usize::from(!n.children.is_empty()),
                Kind::Pixel(_) => s.pixels = true,
                Kind::Adjust(_) => {}
            }
            s.repeats |= n.repeat.is_some();
        }
        Some(s)
    }

    /// Whether a command can be used now.
    pub(crate) fn action_enabled(&self, a: &Action, s: Option<&SelInfo>) -> bool {
        use Action as A;
        let Some(tab) = self.tab() else {
            // With no document open, only what makes or opens one (and the app's own) works.
            return !matches!(
                a,
                A::Close | A::CloseAll | A::Save | A::SaveAs | A::Revert | A::Place | A::Export | A::QuickExport(_) | A::Package | A::DocSetup | A::Print | A::Undo | A::Redo | A::Cut | A::Copy | A::Paste | A::PasteInPlace | A::Delete | A::Duplicate | A::SelectAll | A::Deselect
            );
        };
        let s = match s {
            Some(s) => s,
            None => return true,
        };
        let any = s.count >= 1;
        // Text: while typing in one, or with one chosen.
        let editing = tab.text.is_some();
        let text_on = editing || s.texts >= 1;
        // Pixels: a pixel layer to work on, a pixel selection to change.
        let pixel = tab.active_pixel().is_some();
        let psel = tab.psel.is_some();
        match a {
            A::FontBigger | A::FontSmaller | A::Bold | A::Italic | A::Underline | A::Strike | A::SetCaps(_) | A::ChangeCase(_) | A::Superscript | A::Subscript | A::BaselineNormal | A::TextAlign(_) | A::TextStyle(_) | A::FillPlaceholder => text_on,
            A::InsertChar(_) => editing,
            A::TextMore(k) => match k {
                // Notes, links and index entries go where the caret is; synonyms are of a word.
                0 | 1 | 19 | 20 | 32 | 41 => editing,
                33 | 34 => text_on,
                2 => editing && self.note_at_caret().is_some(),
                _ => true,
            },
            A::TableInText => text_on,
            A::TextOnPath => s.texts >= 1 && s.shapes >= 1,
            A::TextOffPath => tab.selected().iter().any(|n| matches!(&n.kind, Kind::Text(t) if t.opts.path.is_some())),
            A::Unthread => s.texts >= 1,
            A::Adjust(_) | A::AutoTone | A::AutoContrast | A::AutoColor | A::Desaturate | A::Equalize | A::Filter(_) | A::SelectAlpha => pixel,
            A::LastFilter => pixel && self.last_filter.is_some(),
            A::SelectInverse | A::Feather | A::Grow | A::Shrink | A::FillSelection | A::StrokeSelection | A::CropToSelection | A::MaskFromSelection => psel,
            A::CopyMerged => psel || any,
            A::ApplyMask | A::DeleteMask => tab.selected().iter().any(|n| n.mask.is_some()),
            A::AddMask | A::DuplicateLayer | A::DeleteLayer | A::MergeDown | A::SelectSame(_) | A::MakeSymbol | A::MakePattern | A::MakeMotif | A::StepRepeat | A::CropToObjects => any,
            A::Rasterize => s.shapes + s.texts + s.groups >= 1,
            A::ExpandStroke => tab.selected().iter().any(|n| matches!(&n.kind, Kind::Shape(sd) if sd.stroke.visible() && !matches!(sd.geom, Geom::Table(_) | Geom::Chart(_) | Geom::Diagram(_) | Geom::Pack(_)))),
            // Vector objects only (shapes, paths, texts, groups of those).
            A::MakeArrow => self.arrow_source_ok(),
            A::Undo => !tab.undo.is_empty(),
            A::Redo => !tab.redo.is_empty(),
            A::Cut | A::Copy | A::Delete | A::Duplicate | A::Deselect | A::Lock | A::Hide | A::FlipH | A::FlipV | A::Rotate(_) | A::FreeTransform | A::TransformDialog | A::Arrange(_) | A::AlignObjects(_) | A::ShowSection(_) | A::DropShadow | A::OuterGlow | A::ClearEffects | A::Wrap(_) | A::AddToShapes(_) => any,
            A::Repeat(Some(_)) => any,
            A::Repeat(None) | A::ExpandRepeat => s.repeats,
            A::Group => s.count >= 2,
            A::Ungroup => s.groups >= 1,
            A::Boolean(_) => s.shapes + s.texts >= 2,
            A::CompoundPath => s.shapes + s.texts >= 2 || s.paths >= 1 && s.count >= 2,
            A::ReleaseCompound => s.compound,
            A::ClipMask => s.count >= 2,
            A::ReleaseClip => s.clipped,
            A::ClosePath | A::ReversePath => s.paths >= 1,
            A::CreateOutlines => s.shapes + s.texts >= 1,
            A::TextFrameOptions => s.texts >= 1,
            A::FitContent(_) => s.frames || s.clipped,
            A::UnlockAll | A::ShowAll => {
                let unlock = *a == A::UnlockAll;
                let mut found = false;
                if let Some(p) = tab.pages().get(tab.page) {
                    for l in &p.layers {
                        l.walk(&mut |c| {
                            if (unlock && c.locked && !c.is_group()) || (!unlock && !c.visible) {
                                found = true;
                            }
                        });
                    }
                }
                found
            }
            _ => true,
        }
    }

    /// Dims every command of a menu that can't be used now.
    pub(crate) fn gate_items(&self, items: &mut [MItem]) {
        let info = self.sel_info();
        fn rec(app: &App, items: &mut [MItem], info: Option<&SelInfo>) {
            for it in items {
                match it {
                    MItem::Act { act, enabled, .. } => {
                        if *enabled {
                            *enabled = app.action_enabled(act, info);
                        }
                    }
                    MItem::Sub { items, .. } => rec(app, items, info),
                    MItem::Sep => {}
                }
            }
        }
        rec(self, items, info.as_ref());
    }
}
