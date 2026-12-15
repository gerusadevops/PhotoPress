use eframe::egui::{self, Align2, Color32, FontFamily, FontId, Pos2, Rect, Stroke};

use crate::ui::state::TimelineMarker;
use crate::ui::state::TimelineSnapshot;
use crate::ui::theme::{
    COLOR_ACCENT, COLOR_BORDER, COLOR_LABEL, COLOR_MUTED, COLOR_SECTION, COLOR_SURFACE_DARK,
    ICON_FOLDER,
};

pub(super) const RULER_HEIGHT: f32 = 28.0;
pub(super) const RULER_GAP: f32 = 4.0;

const TOP_BAND_HEIGHT: f32 = 12.0;
const CHIP_HEIGHT: f32 = 15.0;
const CHIP_PADDING_X: f32 = 5.0;
const CHIP_GAP: f32 = 3.0;
const DECK_OFFSET: f32 = 22.0;
const MAX_STACKED: usize = 3;
const LABEL_FONT_SIZE: f32 = 10.0;
const DAY_LINE_ALPHA: u8 = 90;

struct ChipLayout<'a> {
    marker: &'a TimelineMarker,
    label: String,
    rect: Rect,
}

/// Paints the temporal ruler and returns the photo index of a clicked marker.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_timeline_ruler(
    ui: &mut egui::Ui,
    origin: Pos2,
    viewport: Rect,
    content_width: f32,
    timeline: Option<&TimelineSnapshot>,
    current: usize,
    stride: f32,
    thumb_display: f32,
    tooltips: bool,
) -> Option<usize> {
    let painter = ui.painter().clone();
    let ruler_top = origin.y;
    let ruler_bottom = origin.y + RULER_HEIGHT;
    let view_left = origin.x + viewport.min.x;
    let view_right = origin.x + viewport.max.x;
    let view_rect = Rect::from_min_max(
        Pos2::new(view_left, ruler_top - 1.0),
        Pos2::new(view_right, ruler_bottom + 1.0),
    );

    painter.line_segment(
        [
            Pos2::new(origin.x, ruler_bottom - 0.5),
            Pos2::new(origin.x + content_width, ruler_bottom - 0.5),
        ],
        Stroke::new(1.0, COLOR_BORDER),
    );

    let timeline = timeline?;
    if timeline.markers.is_empty() {
        return None;
    }

    let visible: Vec<&TimelineMarker> = timeline
        .markers
        .iter()
        .filter(|marker| marker_intersects_viewport(marker, viewport, stride, thumb_display))
        .collect();
    let upcoming: Vec<&TimelineMarker> = timeline
        .markers
        .iter()
        .filter(|marker| {
            (marker.display_pos as f32) * stride > viewport.max.x
                && !marker_intersects_viewport(marker, viewport, stride, thumb_display)
        })
        .take(MAX_STACKED)
        .collect();

    let mut clicked = None;
    let mut last_top_right = f32::NEG_INFINITY;
    let day_font = FontId::new(LABEL_FONT_SIZE, FontFamily::Proportional);
    let folder_font = FontId::new(9.5, FontFamily::Proportional);
    let folder_icon_font = FontId::new(9.0, FontFamily::Name("icons".into()));

    for marker in &visible {
        let photo_left = origin.x + marker.display_pos as f32 * stride;
        if marker.day_start
            && let Some(start_time) = marker.start_time
        {
            painter.line_segment(
                [
                    Pos2::new(photo_left, ruler_top),
                    Pos2::new(photo_left, ruler_bottom),
                ],
                Stroke::new(
                    1.0,
                    Color32::from_rgba_unmultiplied(240, 170, 60, DAY_LINE_ALPHA),
                ),
            );
            let galley =
                painter.layout_no_wrap(start_time.format_day(), day_font.clone(), COLOR_SECTION);
            let x = (photo_left + 2.0).max(last_top_right + 4.0);
            let y = ruler_top + (TOP_BAND_HEIGHT - galley.size().y) * 0.5;
            let rect = Rect::from_min_size(Pos2::new(x, y), galley.size());
            painter.galley(rect.min, galley, COLOR_SECTION);
            if marker_clicked(ui, rect, "ruler-day", marker, tooltips) {
                clicked = Some(marker.original_index);
            }
            last_top_right = rect.right();
        }
        if marker.folder_start
            && let Some(folder) = &marker.folder
        {
            let icon_galley = painter.layout_no_wrap(
                ICON_FOLDER.to_string(),
                folder_icon_font.clone(),
                COLOR_MUTED,
            );
            let name_galley =
                painter.layout_no_wrap(folder.clone(), folder_font.clone(), COLOR_LABEL);
            let total_width = icon_galley.size().x + 3.0 + name_galley.size().x;
            let x = (photo_left + 2.0).max(last_top_right + 4.0);
            if x + total_width <= view_right - 1.0 {
                let pill = Rect::from_min_max(
                    Pos2::new(x - 2.0, ruler_top + 0.5),
                    Pos2::new(x + total_width + 2.0, ruler_top + TOP_BAND_HEIGHT - 0.5),
                );
                painter.rect_filled(
                    pill,
                    egui::CornerRadius::ZERO,
                    Color32::from_rgb(42, 46, 51),
                );
                let center_y = pill.center().y;
                let icon_pos = Pos2::new(x, center_y - icon_galley.size().y * 0.5);
                painter.galley(icon_pos, icon_galley, COLOR_MUTED);
                let name_pos = Pos2::new(
                    x + total_width - name_galley.size().x,
                    center_y - name_galley.size().y * 0.5,
                );
                painter.galley(name_pos, name_galley, COLOR_LABEL);
                if marker_clicked(ui, pill, "ruler-folder", marker, tooltips) {
                    clicked = Some(marker.original_index);
                }
                last_top_right = pill.right();
            }
        }
    }

    let chip_font = FontId::new(LABEL_FONT_SIZE, FontFamily::Proportional);
    let mut chips: Vec<ChipLayout<'_>> = Vec::new();
    let mut previous_right = f32::NEG_INFINITY;
    for marker in &visible {
        let Some(start_time) = marker.start_time else {
            continue;
        };
        let label = start_time.format_time();
        let width = painter
            .layout_no_wrap(label.clone(), chip_font.clone(), COLOR_LABEL)
            .size()
            .x
            + CHIP_PADDING_X * 2.0;
        let anchor = origin.x + marker.display_pos as f32 * stride + thumb_display * 0.5;
        let left = place_chip(
            anchor - width * 0.5,
            width,
            view_left,
            view_right,
            previous_right,
        );
        let rect = Rect::from_min_size(
            Pos2::new(left, ruler_top + RULER_HEIGHT - CHIP_HEIGHT),
            egui::vec2(width, CHIP_HEIGHT),
        );
        previous_right = rect.right();
        chips.push(ChipLayout {
            marker,
            label,
            rect,
        });
    }
    for chip in chips {
        let response = ui.interact(
            chip.rect,
            ui.scope_id()
                .with(("ruler-chip", chip.marker.original_index)),
            egui::Sense::click(),
        );
        let hovered = response.hovered();
        let is_current = burst_is_current(chip.marker, &timeline.eligible_originals, current);
        let fill = if is_current {
            Color32::from_rgb(56, 61, 68)
        } else {
            COLOR_SURFACE_DARK
        };
        let (stroke_color, stroke_width) = if is_current {
            (COLOR_ACCENT, 1.5)
        } else if hovered {
            (COLOR_LABEL, 1.0)
        } else {
            (COLOR_BORDER, 1.0)
        };
        painter.rect_filled(chip.rect, egui::CornerRadius::ZERO, fill);
        painter.rect_stroke(
            chip.rect,
            egui::CornerRadius::ZERO,
            Stroke::new(stroke_width, stroke_color),
            egui::StrokeKind::Inside,
        );
        let text_color = if is_current || hovered {
            COLOR_SECTION
        } else {
            COLOR_LABEL
        };
        painter.text(
            chip.rect.center(),
            Align2::CENTER_CENTER,
            &chip.label,
            chip_font.clone(),
            text_color,
        );
        if hovered {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let response = if tooltips {
            response.on_hover_ui(|ui| {
                ui.label(marker_tooltip(chip.marker));
            })
        } else {
            response
        };
        if response.clicked() {
            clicked = Some(chip.marker.original_index);
        }
    }

    if !upcoming.is_empty() {
        let deck_font = FontId::new(LABEL_FONT_SIZE, FontFamily::Proportional);
        let right = view_right - 2.0;
        let labels: Vec<(&TimelineMarker, String, f32)> = upcoming
            .iter()
            .map(|marker| {
                let label = stacked_label(marker);
                let width = painter
                    .layout_no_wrap(label.clone(), deck_font.clone(), COLOR_SECTION)
                    .size()
                    .x
                    + CHIP_PADDING_X * 2.0;
                (*marker, label, width)
            })
            .collect();
        let nearest_left = right - labels[0].2;
        let cards: Vec<ChipLayout<'_>> = labels
            .into_iter()
            .enumerate()
            .map(|(index, (marker, label, width))| {
                let left = nearest_left - index as f32 * DECK_OFFSET;
                let rect = Rect::from_min_size(
                    Pos2::new(left, ruler_top + RULER_HEIGHT - CHIP_HEIGHT),
                    egui::vec2(width, CHIP_HEIGHT),
                );
                ChipLayout {
                    marker,
                    label,
                    rect,
                }
            })
            .collect();
        let deck_rect = cards
            .iter()
            .fold(cards[0].rect, |acc, card| acc.union(card.rect))
            .intersect(view_rect);
        let response = ui.interact(
            deck_rect,
            ui.scope_id()
                .with(("ruler-deck", cards[0].marker.original_index)),
            egui::Sense::click(),
        );
        let hovered_index = response
            .hover_pos()
            .and_then(|pointer| cards.iter().position(|card| card.rect.contains(pointer)));
        if hovered_index.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        for card in cards.iter().rev() {
            painter.rect_filled(card.rect, egui::CornerRadius::ZERO, COLOR_SURFACE_DARK);
            painter.rect_stroke(
                card.rect,
                egui::CornerRadius::ZERO,
                Stroke::new(1.0, COLOR_BORDER),
                egui::StrokeKind::Inside,
            );
            let card_clip = card.rect.intersect(view_rect);
            painter.with_clip_rect(card_clip).text(
                Pos2::new(card.rect.left() + CHIP_PADDING_X, card.rect.center().y),
                Align2::LEFT_CENTER,
                &card.label,
                deck_font.clone(),
                COLOR_LABEL,
            );
        }
        let response = if tooltips && let Some(index) = hovered_index {
            let marker = cards[index].marker;
            response.on_hover_ui(|ui| {
                ui.label(marker_tooltip(marker));
            })
        } else {
            response
        };
        if response.clicked() {
            let target = response
                .interact_pointer_pos()
                .and_then(|pointer| cards.iter().position(|card| card.rect.contains(pointer)))
                .or(hovered_index)
                .unwrap_or(0);
            clicked = Some(cards[target].marker.original_index);
        }
    }

    clicked
}

fn marker_intersects_viewport(
    marker: &TimelineMarker,
    viewport: Rect,
    stride: f32,
    thumb_display: f32,
) -> bool {
    let left = marker.display_pos as f32 * stride;
    let right = left + thumb_display;
    right >= viewport.min.x && left <= viewport.max.x
}

fn place_chip(
    desired_left: f32,
    width: f32,
    view_left: f32,
    view_right: f32,
    previous_right: f32,
) -> f32 {
    let mut left = desired_left
        .max(view_left + 2.0)
        .max(previous_right + CHIP_GAP);
    if left + width > view_right - 2.0 {
        left = (view_right - 2.0 - width).max(previous_right + CHIP_GAP);
    }
    left
}

fn burst_is_current(marker: &TimelineMarker, originals: &[usize], current: usize) -> bool {
    originals
        .get(marker.burst_range.clone())
        .is_some_and(|members| members.binary_search(&current).is_ok())
}

fn stacked_label(marker: &TimelineMarker) -> String {
    match (marker.start_time, marker.day_start) {
        (Some(time), true) => format!("{} · {}", time.format_day(), time.format_time()),
        (Some(time), false) => time.format_time(),
        (None, _) => marker
            .folder
            .clone()
            .unwrap_or_else(|| format!("{} photos", marker.count)),
    }
}

fn marker_tooltip(marker: &TimelineMarker) -> String {
    let mut parts = Vec::new();
    if let Some(time) = marker.start_time {
        parts.push(format!(
            "{} · {}",
            time.format_date(),
            time.format_time_range(marker.end_time)
        ));
    }
    let plural = if marker.count == 1 { "" } else { "s" };
    parts.push(format!("{} photo{plural}", marker.count));
    if let Some(folder) = &marker.folder {
        parts.push(folder.clone());
    }
    parts.join(" · ")
}

fn marker_clicked(
    ui: &mut egui::Ui,
    rect: Rect,
    kind: &str,
    marker: &TimelineMarker,
    tooltips: bool,
) -> bool {
    let response = ui.interact(
        rect,
        ui.scope_id().with((kind, marker.original_index)),
        egui::Sense::click(),
    );
    let hovered = response.hovered();
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let response = if tooltips && hovered {
        response.on_hover_ui(|ui| {
            ui.label(marker_tooltip(marker));
        })
    } else {
        response
    };
    response.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_chips_inside_the_viewport_without_overlapping() {
        let left = place_chip(100.0, 40.0, 0.0, 300.0, f32::NEG_INFINITY);
        assert_eq!(left, 100.0);
        let next = place_chip(105.0, 40.0, 0.0, 300.0, left + 40.0);
        assert_eq!(next, 143.0);
        let clamped = place_chip(280.0, 40.0, 0.0, 300.0, f32::NEG_INFINITY);
        assert_eq!(clamped, 258.0);
    }
}
