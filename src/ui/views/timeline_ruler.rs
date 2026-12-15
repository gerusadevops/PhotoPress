use eframe::egui::{self, Align2, Color32, FontFamily, FontId, Pos2, Rect, Stroke};

use crate::ui::state::{
    SideStackAnimation, StackColumnState, TimelineMarker, TimelineSnapshot, TimelineStackAnimations,
};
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
const STACK_GAP: f32 = 4.0;
const DECK_MARGIN: f32 = 2.0;
const MAX_STACKED_MOMENTS: usize = 3;
const CANDIDATE_LIMIT: usize = 32;
const MAX_CHIP_WIDTH: f32 = 160.0;
const STACK_WINDOW_EXTRA: f32 = 320.0;
const LABEL_FONT_SIZE: f32 = 10.0;
const FOLDER_FONT_SIZE: f32 = 9.5;
const FOLDER_ICON_SIZE: f32 = 9.0;
const DAY_LINE_ALPHA: u8 = 90;
const STACK_ANIMATION_SECONDS: f64 = 0.22;
const STACK_ENTER_OFFSET: f32 = 18.0;
const STACK_EXIT_OFFSET: f32 = 24.0;

struct ChipLayout<'a> {
    marker: &'a TimelineMarker,
    label: String,
    rect: Rect,
}

struct DrawnColumn<'a> {
    marker: &'a TimelineMarker,
    state: StackColumnState,
    time_label: String,
    rect: Rect,
    chip_rect: Rect,
    interactive: bool,
}

struct StackCandidate<'a> {
    marker: &'a TimelineMarker,
    aligned_left_u: f32,
    stacked_width: f32,
    u_anchor: f32,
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
    animations: &mut TimelineStackAnimations,
    tooltips: bool,
) -> Option<usize> {
    let painter = ui.painter().clone();
    let now = ui.input(|input| input.time);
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

    let chip_font = label_font();
    let mut day_positions: Vec<usize> = timeline
        .markers
        .iter()
        .filter(|marker| marker.day_start)
        .map(|marker| marker.display_pos)
        .collect();
    let mut folder_positions: Vec<usize> = timeline
        .markers
        .iter()
        .filter(|marker| marker.folder_start)
        .map(|marker| marker.display_pos)
        .collect();
    let mut left_stack: Vec<&TimelineMarker> = Vec::new();
    let mut right_stack: Vec<&TimelineMarker> = Vec::new();
    let mut free_left_content = viewport.min.x;
    let mut free_right_content = viewport.max.x;
    let mut chips: Vec<ChipLayout<'_>> = Vec::new();

    for _ in 0..6 {
        let day_snapshot = day_positions.clone();
        let folder_snapshot = folder_positions.clone();
        let measure = |marker: &TimelineMarker| -> (f32, f32) {
            let show_day = day_snapshot.contains(&marker.display_pos);
            let show_folder = folder_snapshot.contains(&marker.display_pos);
            (
                aligned_chip_width(&painter, marker, thumb_display),
                stacked_column_width(&painter, marker, show_day, show_folder),
            )
        };
        left_stack = compute_side_stack(
            &timeline.markers,
            DeckSide::Left,
            viewport.min.x,
            viewport.max.x,
            stride,
            thumb_display,
            &measure,
        );
        right_stack = compute_side_stack(
            &timeline.markers,
            DeckSide::Right,
            viewport.min.x,
            viewport.max.x,
            stride,
            thumb_display,
            &measure,
        );
        free_left_content = stack_inner_edge(
            DeckSide::Left,
            &left_stack,
            viewport.min.x,
            viewport.max.x,
            &measure,
        )
        .unwrap_or(viewport.min.x);
        free_right_content = stack_inner_edge(
            DeckSide::Right,
            &right_stack,
            viewport.min.x,
            viewport.max.x,
            &measure,
        )
        .unwrap_or(viewport.max.x);

        let mut stacked_positions: Vec<usize> =
            Vec::with_capacity(left_stack.len() + right_stack.len());
        stacked_positions.extend(
            left_stack
                .iter()
                .chain(right_stack.iter())
                .map(|marker| marker.display_pos),
        );
        let visible: Vec<&TimelineMarker> = timeline
            .markers
            .iter()
            .filter(|marker| !stacked_positions.contains(&marker.display_pos))
            .filter(|marker| marker_intersects_viewport(marker, viewport, stride, thumb_display))
            .collect();

        let chip_view_left = origin.x + free_left_content + CHIP_GAP;
        let chip_view_right = origin.x + free_right_content - CHIP_GAP;
        chips.clear();
        let mut previous_right = f32::NEG_INFINITY;
        if chip_view_right > chip_view_left + 2.0 {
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
                    chip_view_left,
                    chip_view_right,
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
        }

        let mut displayed: Vec<&TimelineMarker> =
            Vec::with_capacity(left_stack.len() + chips.len() + right_stack.len());
        displayed.extend(left_stack.iter().copied());
        displayed.extend(chips.iter().map(|chip| chip.marker));
        displayed.extend(right_stack.iter().copied());
        let (new_day, new_folder) = assign_top_labels(&displayed);
        if new_day == day_positions && new_folder == folder_positions {
            break;
        }
        day_positions = new_day;
        folder_positions = new_folder;
    }

    let mut clicked = None;
    let day_font = label_font();
    let folder_font = folder_font();
    let folder_icon_font = folder_icon_font();
    let mut last_top_right = f32::NEG_INFINITY;
    let free_left_screen = origin.x + free_left_content + CHIP_GAP;
    let free_right_screen = origin.x + free_right_content - CHIP_GAP;
    for chip in &chips {
        let marker = chip.marker;
        let photo_left = origin.x + marker.display_pos as f32 * stride;
        if day_positions.contains(&marker.display_pos)
            && let Some(start_time) = marker.start_time
        {
            let galley =
                painter.layout_no_wrap(start_time.format_day(), day_font.clone(), COLOR_SECTION);
            let width = galley.size().x;
            let x = (photo_left + 2.0)
                .max(last_top_right + 4.0)
                .max(free_left_screen);
            if x + width <= free_right_screen {
                let line_x = photo_left.max(free_left_screen);
                painter.line_segment(
                    [
                        Pos2::new(line_x, ruler_top),
                        Pos2::new(line_x, ruler_bottom),
                    ],
                    Stroke::new(
                        1.0,
                        Color32::from_rgba_unmultiplied(240, 170, 60, DAY_LINE_ALPHA),
                    ),
                );
                let y = ruler_top + (TOP_BAND_HEIGHT - galley.size().y) * 0.5;
                let rect = Rect::from_min_size(Pos2::new(x, y), galley.size());
                painter.galley(rect.min, galley, COLOR_SECTION);
                if marker_clicked(ui, rect, "ruler-day", marker, tooltips) {
                    clicked = Some(marker.original_index);
                }
                last_top_right = rect.right();
            }
        }
        if folder_positions.contains(&marker.display_pos)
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
            let x = (photo_left + 2.0)
                .max(last_top_right + 4.0)
                .max(free_left_screen);
            if x + total_width <= free_right_screen {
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

    if let Some(index) = paint_deck(
        ui,
        &painter,
        view_left,
        view_right,
        ruler_top,
        view_rect,
        &left_stack,
        DeckSide::Left,
        &timeline.markers,
        &timeline.eligible_originals,
        current,
        &day_positions,
        &folder_positions,
        &mut animations.left,
        now,
        tooltips,
    ) {
        clicked = Some(index);
    }
    if let Some(index) = paint_deck(
        ui,
        &painter,
        view_left,
        view_right,
        ruler_top,
        view_rect,
        &right_stack,
        DeckSide::Right,
        &timeline.markers,
        &timeline.eligible_originals,
        current,
        &day_positions,
        &folder_positions,
        &mut animations.right,
        now,
        tooltips,
    ) {
        clicked = Some(index);
    }
    clicked
}

#[derive(Clone, Copy)]
enum DeckSide {
    Left,
    Right,
}

#[allow(clippy::too_many_arguments)]
fn paint_deck(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    view_left: f32,
    view_right: f32,
    ruler_top: f32,
    view_rect: Rect,
    markers: &[&TimelineMarker],
    side: DeckSide,
    all_markers: &[TimelineMarker],
    eligible_originals: &[usize],
    current: usize,
    day_positions: &[usize],
    folder_positions: &[usize],
    animation: &mut SideStackAnimation,
    now: f64,
    tooltips: bool,
) -> Option<usize> {
    let deck_font = label_font();
    let column_width = |marker: &TimelineMarker| {
        stacked_column_width(
            painter,
            marker,
            day_positions.contains(&marker.display_pos),
            folder_positions.contains(&marker.display_pos),
        )
    };
    let total_width = markers
        .iter()
        .map(|marker| column_width(marker))
        .sum::<f32>()
        + STACK_GAP * markers.len().saturating_sub(1) as f32;
    let mut cursor_rel = match side {
        DeckSide::Left => DECK_MARGIN,
        DeckSide::Right => -DECK_MARGIN - total_width,
    };
    let mut target_states = Vec::with_capacity(markers.len());
    for marker in deck_visual_markers(markers, side) {
        let width = column_width(marker);
        target_states.push(StackColumnState {
            display_pos: marker.display_pos,
            x_rel: cursor_rel,
            width,
            alpha: 1.0,
            show_day: day_positions.contains(&marker.display_pos),
            show_folder: folder_positions.contains(&marker.display_pos),
        });
        cursor_rel += width + STACK_GAP;
    }
    let interactive_positions: Vec<usize> = target_states
        .iter()
        .map(|state| state.display_pos)
        .collect();
    let (visual_states, animating) = animate_stack_columns(animation, target_states, side, now);
    if animating {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(16));
    }
    let anchor_x = match side {
        DeckSide::Left => view_left,
        DeckSide::Right => view_right,
    };
    let mut columns = Vec::with_capacity(visual_states.len());
    for state in visual_states {
        if state.alpha <= 0.005 {
            continue;
        }
        let Some(marker) = marker_by_position(all_markers, state.display_pos) else {
            continue;
        };
        let screen_left = anchor_x + state.x_rel;
        let rect = Rect::from_min_size(
            Pos2::new(screen_left, ruler_top),
            egui::vec2(state.width, RULER_HEIGHT),
        );
        let chip_rect = Rect::from_min_size(
            Pos2::new(screen_left, ruler_top + RULER_HEIGHT - CHIP_HEIGHT),
            egui::vec2(state.width, CHIP_HEIGHT),
        );
        columns.push(DrawnColumn {
            marker,
            time_label: stacked_time_label(marker),
            interactive: interactive_positions.contains(&marker.display_pos),
            state,
            rect,
            chip_rect,
        });
    }
    if columns.is_empty() {
        return None;
    }
    let interactive_columns: Vec<usize> = columns
        .iter()
        .enumerate()
        .filter(|(_, column)| column.interactive)
        .map(|(index, _)| index)
        .collect();
    let side_key = match side {
        DeckSide::Left => "ruler-deck-left",
        DeckSide::Right => "ruler-deck-right",
    };
    let mut response = None;
    let mut hovered_index = None;
    if let Some(&first) = interactive_columns.first() {
        let deck_rect = interactive_columns
            .iter()
            .fold(columns[first].rect, |acc, &index| {
                acc.union(columns[index].rect)
            })
            .intersect(view_rect);
        let resp = ui.interact(
            deck_rect,
            ui.scope_id()
                .with((side_key, columns[first].marker.original_index)),
            egui::Sense::click(),
        );
        hovered_index = resp.hover_pos().and_then(|pointer| {
            interactive_columns
                .iter()
                .copied()
                .find(|&index| columns[index].rect.contains(pointer))
        });
        if hovered_index.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        response = Some(resp);
    }
    for column in &columns {
        let marker = column.marker;
        let alpha = column.state.alpha.clamp(0.0, 1.0);
        if let Some(day) = stacked_day_label(marker, column.state.show_day) {
            painter.line_segment(
                [
                    Pos2::new(column.rect.left(), ruler_top),
                    Pos2::new(column.rect.left(), ruler_top + RULER_HEIGHT),
                ],
                Stroke::new(
                    1.0,
                    fade(
                        Color32::from_rgba_unmultiplied(240, 170, 60, DAY_LINE_ALPHA),
                        alpha,
                    ),
                ),
            );
            painter.text(
                Pos2::new(column.rect.left() + 2.0, ruler_top + TOP_BAND_HEIGHT * 0.5),
                Align2::LEFT_CENTER,
                day,
                label_font(),
                fade(COLOR_SECTION, alpha),
            );
        }
        if let Some(folder) = stacked_folder_label(marker, column.state.show_folder) {
            let day_width = stacked_day_label(marker, column.state.show_day)
                .map(|day| {
                    painter
                        .layout_no_wrap(day, label_font(), fade(COLOR_SECTION, alpha))
                        .size()
                        .x
                })
                .unwrap_or(0.0);
            let x = if day_width > 0.0 {
                column.rect.left() + 2.0 + day_width + 6.0
            } else {
                column.rect.left() + 2.0
            };
            let icon_galley = painter.layout_no_wrap(
                ICON_FOLDER.to_string(),
                folder_icon_font(),
                fade(COLOR_MUTED, alpha),
            );
            let name_galley =
                painter.layout_no_wrap(folder.to_string(), folder_font(), fade(COLOR_LABEL, alpha));
            let icon_width = icon_galley.size().x;
            let icon_height = icon_galley.size().y;
            let name_height = name_galley.size().y;
            let content_width = icon_width + 3.0 + name_galley.size().x;
            let pill = Rect::from_min_max(
                Pos2::new(x - 2.0, ruler_top + 0.5),
                Pos2::new(x + content_width + 2.0, ruler_top + TOP_BAND_HEIGHT - 0.5),
            );
            painter.rect_filled(
                pill,
                egui::CornerRadius::ZERO,
                fade(Color32::from_rgb(42, 46, 51), alpha),
            );
            let center_y = pill.center().y;
            painter.galley(
                Pos2::new(x, center_y - icon_height * 0.5),
                icon_galley,
                fade(COLOR_MUTED, alpha),
            );
            painter.galley(
                Pos2::new(x + icon_width + 3.0, center_y - name_height * 0.5),
                name_galley,
                fade(COLOR_LABEL, alpha),
            );
        }
        let is_current = burst_is_current(marker, eligible_originals, current);
        let fill = if is_current {
            Color32::from_rgb(56, 61, 68)
        } else {
            COLOR_SURFACE_DARK
        };
        let (stroke_color, stroke_width) = if is_current {
            (COLOR_ACCENT, 1.5)
        } else {
            (COLOR_BORDER, 1.0)
        };
        painter.rect_filled(
            column.chip_rect,
            egui::CornerRadius::ZERO,
            fade(fill, alpha),
        );
        painter.rect_stroke(
            column.chip_rect,
            egui::CornerRadius::ZERO,
            Stroke::new(stroke_width, fade(stroke_color, alpha)),
            egui::StrokeKind::Inside,
        );
        let text_color = if is_current {
            COLOR_SECTION
        } else {
            COLOR_LABEL
        };
        painter.text(
            column.chip_rect.center(),
            Align2::CENTER_CENTER,
            &column.time_label,
            deck_font.clone(),
            fade(text_color, alpha),
        );
    }
    if let Some(resp) = response {
        let resp = if tooltips && let Some(index) = hovered_index {
            let marker = columns[index].marker;
            resp.on_hover_ui(|ui| {
                ui.label(marker_tooltip(marker));
            })
        } else {
            resp
        };
        if resp.clicked()
            && let Some(pointer) = resp.interact_pointer_pos()
            && let Some(index) = interactive_columns
                .iter()
                .copied()
                .find(|&index| columns[index].rect.contains(pointer))
        {
            return Some(columns[index].marker.original_index);
        }
    }
    None
}

fn animate_stack_columns(
    animation: &mut SideStackAnimation,
    target: Vec<StackColumnState>,
    side: DeckSide,
    now: f64,
) -> (Vec<StackColumnState>, bool) {
    if !animation.initialized {
        animation.initialized = true;
        animation.animating = false;
        animation.from.clear();
        animation.target = target.clone();
        return (target, false);
    }
    if animation.target != target {
        let should_animate =
            animation.target.len() == MAX_STACKED_MOMENTS && target.len() == MAX_STACKED_MOMENTS;
        if should_animate {
            animation.from = visual_columns(animation, side, now);
            animation.target = target;
            animation.started_at = now;
            animation.animating = true;
        } else {
            animation.animating = false;
            animation.from.clear();
            animation.target = target.clone();
            return (target, false);
        }
    } else if animation.animating && now - animation.started_at >= STACK_ANIMATION_SECONDS {
        animation.animating = false;
        animation.from.clear();
    }
    if !animation.animating {
        return (animation.target.clone(), false);
    }
    let elapsed = (now - animation.started_at).max(0.0);
    if elapsed >= STACK_ANIMATION_SECONDS {
        animation.animating = false;
        animation.from.clear();
        return (animation.target.clone(), false);
    }
    (visual_columns(animation, side, now), true)
}

fn visual_columns(
    animation: &SideStackAnimation,
    side: DeckSide,
    now: f64,
) -> Vec<StackColumnState> {
    if !animation.animating {
        return animation.target.clone();
    }
    let elapsed = (now - animation.started_at).max(0.0);
    let progress = (elapsed / STACK_ANIMATION_SECONDS).clamp(0.0, 1.0) as f32;
    let eased = 1.0 - (1.0 - progress).powi(3);
    let inward = match side {
        DeckSide::Left => 1.0,
        DeckSide::Right => -1.0,
    };
    let outward = -inward;
    let mut visual = Vec::new();
    for from in &animation.from {
        if animation
            .target
            .iter()
            .all(|target| target.display_pos != from.display_pos)
        {
            visual.push(StackColumnState {
                display_pos: from.display_pos,
                x_rel: from.x_rel + outward * STACK_EXIT_OFFSET * eased,
                width: from.width,
                alpha: from.alpha * (1.0 - eased),
                show_day: from.show_day,
                show_folder: from.show_folder,
            });
        }
    }
    for target in &animation.target {
        if let Some(from) = animation
            .from
            .iter()
            .find(|from| from.display_pos == target.display_pos)
        {
            visual.push(StackColumnState {
                display_pos: target.display_pos,
                x_rel: lerp(from.x_rel, target.x_rel, eased),
                width: lerp(from.width, target.width, eased),
                alpha: lerp(from.alpha, 1.0, eased),
                show_day: target.show_day,
                show_folder: target.show_folder,
            });
        } else {
            let start_x = target.x_rel + inward * STACK_ENTER_OFFSET;
            visual.push(StackColumnState {
                display_pos: target.display_pos,
                x_rel: lerp(start_x, target.x_rel, eased),
                width: target.width,
                alpha: eased,
                show_day: target.show_day,
                show_folder: target.show_folder,
            });
        }
    }
    visual
}

fn lerp(from: f32, to: f32, progress: f32) -> f32 {
    from + (to - from) * progress
}

fn fade(color: Color32, alpha: f32) -> Color32 {
    if alpha >= 0.999 {
        return color;
    }
    Color32::from_rgba_unmultiplied(
        color.r(),
        color.g(),
        color.b(),
        (f32::from(color.a()) * alpha.clamp(0.0, 1.0)).round() as u8,
    )
}

fn marker_by_position(markers: &[TimelineMarker], display_pos: usize) -> Option<&TimelineMarker> {
    markers
        .binary_search_by_key(&display_pos, |marker| marker.display_pos)
        .ok()
        .map(|index| &markers[index])
}

fn deck_visual_markers<'a>(
    markers: &[&'a TimelineMarker],
    side: DeckSide,
) -> Vec<&'a TimelineMarker> {
    match side {
        DeckSide::Left => markers.iter().rev().copied().collect(),
        DeckSide::Right => markers.to_vec(),
    }
}

fn assign_top_labels(displayed: &[&TimelineMarker]) -> (Vec<usize>, Vec<usize>) {
    let mut markers = displayed.to_vec();
    markers.sort_by_key(|marker| marker.display_pos);
    let mut day_positions = Vec::new();
    let mut folder_positions = Vec::new();
    let mut previous_day: Option<i64> = None;
    let mut previous_folder: Option<&str> = None;
    for marker in markers {
        if let Some(time) = marker.start_time {
            let day = time.day_number();
            if previous_day != Some(day) {
                day_positions.push(marker.display_pos);
                previous_day = Some(day);
            }
        } else {
            previous_day = None;
        }
        let folder = marker.folder.as_deref();
        if folder != previous_folder {
            if folder.is_some() {
                folder_positions.push(marker.display_pos);
            }
            previous_folder = folder;
        }
    }
    (day_positions, folder_positions)
}

fn compute_side_stack<'a>(
    markers: &'a [TimelineMarker],
    side: DeckSide,
    view_min: f32,
    view_max: f32,
    stride: f32,
    thumb_display: f32,
    measure: &impl Fn(&TimelineMarker) -> (f32, f32),
) -> Vec<&'a TimelineMarker> {
    let anchor = |marker: &TimelineMarker| marker.display_pos as f32 * stride + thumb_display * 0.5;
    let window = MAX_STACKED_MOMENTS as f32 * MAX_CHIP_WIDTH + STACK_WINDOW_EXTRA;
    let (edge_u, candidates_slice) = match side {
        DeckSide::Left => {
            let end = markers.partition_point(|marker| anchor(marker) <= view_min + window);
            let start = end.saturating_sub(CANDIDATE_LIMIT);
            (view_min + DECK_MARGIN, &markers[start..end])
        }
        DeckSide::Right => {
            let start = markers.partition_point(|marker| anchor(marker) < view_max - window);
            let end = (start + CANDIDATE_LIMIT).min(markers.len());
            (-view_max + DECK_MARGIN, &markers[start..end])
        }
    };
    let mut candidates: Vec<StackCandidate<'_>> = candidates_slice
        .iter()
        .map(|marker| {
            let (aligned_width, stacked_width) = measure(marker);
            let x = anchor(marker);
            let u_anchor = match side {
                DeckSide::Left => x,
                DeckSide::Right => -x,
            };
            StackCandidate {
                marker,
                aligned_left_u: u_anchor - aligned_width * 0.5,
                stacked_width,
                u_anchor,
            }
        })
        .collect();
    candidates.sort_by(|a, b| a.u_anchor.total_cmp(&b.u_anchor));

    let mut colliding = 0usize;
    for candidate in &candidates {
        let boundary_u = if colliding == 0 {
            edge_u
        } else {
            let first = colliding.saturating_sub(MAX_STACKED_MOMENTS);
            let existing = &candidates[first..colliding];
            let total_width = existing
                .iter()
                .map(|candidate| candidate.stacked_width)
                .sum::<f32>()
                + STACK_GAP * (existing.len() - 1) as f32;
            edge_u + total_width
        };
        if candidate.aligned_left_u <= boundary_u {
            colliding += 1;
        } else {
            break;
        }
    }
    if colliding == 0 {
        return Vec::new();
    }
    let first = colliding.saturating_sub(MAX_STACKED_MOMENTS);
    let mut members: Vec<&TimelineMarker> = candidates[first..colliding]
        .iter()
        .map(|candidate| candidate.marker)
        .collect();
    members.reverse();
    members
}

fn stack_inner_edge(
    side: DeckSide,
    members: &[&TimelineMarker],
    view_min: f32,
    view_max: f32,
    measure: &impl Fn(&TimelineMarker) -> (f32, f32),
) -> Option<f32> {
    if members.is_empty() {
        return None;
    }
    let total_width = members.iter().map(|member| measure(member).1).sum::<f32>()
        + STACK_GAP * (members.len() - 1) as f32;
    Some(match side {
        DeckSide::Left => view_min + DECK_MARGIN + total_width,
        DeckSide::Right => view_max - DECK_MARGIN - total_width,
    })
}

fn label_font() -> FontId {
    FontId::new(LABEL_FONT_SIZE, FontFamily::Proportional)
}

fn folder_font() -> FontId {
    FontId::new(FOLDER_FONT_SIZE, FontFamily::Proportional)
}

fn folder_icon_font() -> FontId {
    FontId::new(FOLDER_ICON_SIZE, FontFamily::Name("icons".into()))
}

fn aligned_chip_width(painter: &egui::Painter, marker: &TimelineMarker, thumb_display: f32) -> f32 {
    match marker.start_time {
        Some(time) => {
            painter
                .layout_no_wrap(time.format_time(), label_font(), COLOR_LABEL)
                .size()
                .x
                + CHIP_PADDING_X * 2.0
        }
        None => thumb_display,
    }
}

fn stacked_time_label(marker: &TimelineMarker) -> String {
    match marker.start_time {
        Some(time) => time.format_time(),
        None => marker
            .folder
            .clone()
            .unwrap_or_else(|| format!("{} photos", marker.count)),
    }
}

fn stacked_day_label(marker: &TimelineMarker, show_day: bool) -> Option<String> {
    show_day
        .then(|| marker.start_time.map(|time| time.format_day()))
        .flatten()
}

fn stacked_folder_label(marker: &TimelineMarker, show_folder: bool) -> Option<&str> {
    show_folder.then_some(marker.folder.as_deref()).flatten()
}

fn stacked_top_width(
    painter: &egui::Painter,
    marker: &TimelineMarker,
    show_day: bool,
    show_folder: bool,
) -> f32 {
    let day_width = stacked_day_label(marker, show_day)
        .map(|day| {
            painter
                .layout_no_wrap(day, label_font(), COLOR_SECTION)
                .size()
                .x
        })
        .unwrap_or(0.0);
    let folder_width = stacked_folder_label(marker, show_folder)
        .map(|folder| {
            painter
                .layout_no_wrap(ICON_FOLDER.to_string(), folder_icon_font(), COLOR_MUTED)
                .size()
                .x
                + 3.0
                + painter
                    .layout_no_wrap(folder.to_string(), folder_font(), COLOR_LABEL)
                    .size()
                    .x
        })
        .unwrap_or(0.0);
    let mut width = 0.0;
    if day_width > 0.0 {
        width += day_width;
    }
    if folder_width > 0.0 {
        if width > 0.0 {
            width += 6.0;
        }
        width += folder_width;
    }
    if width > 0.0 { width + 4.0 } else { width }
}

fn stacked_column_width(
    painter: &egui::Painter,
    marker: &TimelineMarker,
    show_day: bool,
    show_folder: bool,
) -> f32 {
    let time_width = painter
        .layout_no_wrap(stacked_time_label(marker), label_font(), COLOR_LABEL)
        .size()
        .x
        + CHIP_PADDING_X * 2.0;
    time_width.max(stacked_top_width(painter, marker, show_day, show_folder))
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

    fn marker(display_pos: usize) -> TimelineMarker {
        TimelineMarker {
            display_pos,
            original_index: display_pos,
            burst_range: 0..1,
            start_time: Some(
                crate::domain::timeline::PhotoTime::new(2026, 11, 6, 9, 0, 0).unwrap(),
            ),
            end_time: None,
            day_start: false,
            folder_start: false,
            folder: None,
            count: 1,
        }
    }

    fn measure_fixed(_: &TimelineMarker) -> (f32, f32) {
        (40.0, 40.0)
    }

    #[test]
    fn left_stack_keeps_the_three_nearest_previous_moments_in_order() {
        let markers: Vec<TimelineMarker> = (0..=6).map(marker).collect();
        let stack = compute_side_stack(
            &markers,
            DeckSide::Left,
            0.0,
            1000.0,
            36.0,
            32.0,
            &measure_fixed,
        );
        let positions: Vec<usize> = stack.iter().map(|m| m.display_pos).collect();
        assert_eq!(positions, vec![3, 2, 1]);
    }

    #[test]
    fn right_stack_keeps_the_three_nearest_upcoming_moments_in_order() {
        let markers: Vec<TimelineMarker> = (10..=17).map(marker).collect();
        let stack = compute_side_stack(
            &markers,
            DeckSide::Right,
            0.0,
            600.0,
            36.0,
            32.0,
            &measure_fixed,
        );
        let positions: Vec<usize> = stack.iter().map(|m| m.display_pos).collect();
        assert_eq!(positions, vec![13, 14, 15]);
    }

    #[test]
    fn stacked_burst_stays_pinned_until_the_next_burst_joins_it() {
        let markers = vec![marker(0), marker(32)];
        let at_scroll = compute_side_stack(
            &markers,
            DeckSide::Left,
            400.0,
            780.0,
            36.0,
            32.0,
            &measure_fixed,
        );
        let positions: Vec<usize> = at_scroll.iter().map(|m| m.display_pos).collect();
        assert_eq!(positions, vec![0]);

        let next_burst = compute_side_stack(
            &markers,
            DeckSide::Left,
            1130.0,
            1510.0,
            36.0,
            32.0,
            &measure_fixed,
        );
        let positions: Vec<usize> = next_burst.iter().map(|m| m.display_pos).collect();
        assert_eq!(positions, vec![32, 0]);
    }

    #[test]
    fn deck_places_farthest_outward_and_nearest_toward_center() {
        let markers = [marker(32), marker(0)];
        let refs: Vec<&TimelineMarker> = markers.iter().collect();
        let left: Vec<usize> = deck_visual_markers(&refs, DeckSide::Left)
            .iter()
            .map(|marker| marker.display_pos)
            .collect();
        assert_eq!(left, vec![0, 32]);
        let right: Vec<usize> = deck_visual_markers(&refs, DeckSide::Right)
            .iter()
            .map(|marker| marker.display_pos)
            .collect();
        assert_eq!(right, vec![32, 0]);
    }

    #[test]
    fn top_labels_follow_the_earliest_displayed_marker_of_each_group() {
        let mut older = marker(40);
        older.start_time =
            Some(crate::domain::timeline::PhotoTime::new(2026, 11, 6, 10, 0, 0).unwrap());
        let mut next_day = marker(50);
        next_day.start_time =
            Some(crate::domain::timeline::PhotoTime::new(2026, 11, 7, 9, 0, 0).unwrap());
        let (days, _) = assign_top_labels(&[&next_day, &older]);
        assert_eq!(days, vec![40, 50]);

        let mut first = marker(10);
        first.folder = Some("day1".to_string());
        let mut second = marker(20);
        second.folder = Some("day1".to_string());
        let mut third = marker(30);
        third.folder = Some("day2".to_string());
        let (_, folders) = assign_top_labels(&[&third, &second, &first]);
        assert_eq!(folders, vec![10, 30]);
    }

    fn column_state(display_pos: usize, x_rel: f32) -> StackColumnState {
        StackColumnState {
            display_pos,
            x_rel,
            width: 40.0,
            alpha: 1.0,
            show_day: false,
            show_folder: false,
        }
    }

    #[test]
    fn replacement_animates_only_once_the_stack_is_full() {
        let mut animation = SideStackAnimation::default();
        let growing = [
            vec![column_state(0, 2.0)],
            vec![column_state(0, 2.0), column_state(1, 46.0)],
            vec![
                column_state(0, 2.0),
                column_state(1, 46.0),
                column_state(2, 90.0),
            ],
        ];
        for (index, target) in growing.iter().enumerate() {
            let (visual, animating) = animate_stack_columns(
                &mut animation,
                target.clone(),
                DeckSide::Left,
                1.0 + index as f64,
            );
            assert!(!animating);
            assert_eq!(&visual, target);
        }

        let second = vec![
            column_state(1, 2.0),
            column_state(2, 46.0),
            column_state(3, 90.0),
        ];
        let (visual, animating) =
            animate_stack_columns(&mut animation, second.clone(), DeckSide::Left, 4.0);
        assert!(animating);
        assert_eq!(visual.len(), 4);
        let ghost = visual.iter().find(|c| c.display_pos == 0).unwrap();
        assert_eq!(ghost.x_rel, 2.0);
        assert_eq!(ghost.alpha, 1.0);
        let shifted = visual.iter().find(|c| c.display_pos == 1).unwrap();
        assert_eq!(shifted.x_rel, 46.0);
        let entering = visual.iter().find(|c| c.display_pos == 3).unwrap();
        assert_eq!(entering.x_rel, 90.0 + STACK_ENTER_OFFSET);
        assert_eq!(entering.alpha, 0.0);

        let (finished, animating) = animate_stack_columns(
            &mut animation,
            second.clone(),
            DeckSide::Left,
            4.0 + STACK_ANIMATION_SECONDS + 0.01,
        );
        assert!(!animating);
        assert_eq!(finished, second);
    }

    #[test]
    fn date_and_time_markers_keep_separate_labels() {
        let mut day_marker = marker(0);
        day_marker.day_start = true;
        assert_eq!(
            stacked_day_label(&day_marker, true).as_deref(),
            Some("Nov 6")
        );
        assert_eq!(stacked_time_label(&day_marker), "9am");
    }
}
