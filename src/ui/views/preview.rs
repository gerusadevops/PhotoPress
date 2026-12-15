use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, RichText};

use super::timeline_ruler::{RULER_GAP, RULER_HEIGHT, paint_timeline_ruler};
use crate::domain::options::{ExifMode, validate_subfolder};
use crate::domain::timeline::{BURST_GAP_SECONDS, PhotoTime, TimelineEntry, detect_bursts};
use crate::ui::app::PhotoPressApp;
use crate::ui::format::format_bytes;
use crate::ui::state::{
    Preview, PreviewList, PreviewRequestKey, PreviewScanKey, ThumbState, TimelineCache,
    TimelineCacheKey, TimelineMarker, TimelineSnapshot, step_index,
};
use crate::ui::theme::{COLOR_ACCENT, COLOR_BORDER, COLOR_ERROR, COLOR_LABEL, COLOR_SURFACE_DARK};
use crate::ui::widgets::muted;
use crate::ui::workers::{FolderScanRequest, PreviewRequest, ThumbnailRequest, TimelineRequest};

const THUMB_DISPLAY: f32 = 32.0;
const THUMB_GAP: f32 = 4.0;
const THUMB_STRIDE: f32 = THUMB_DISPLAY + THUMB_GAP;
const FAVORITE_MARKER_SIZE: f32 = 9.0;
const THUMB_STRIP_HEIGHT: f32 = THUMB_DISPLAY + 6.0;
const TIMELINE_SECTION_HEIGHT: f32 = RULER_HEIGHT + RULER_GAP + THUMB_STRIP_HEIGHT;
const THUMB_IDLE_DELAY: Duration = Duration::from_millis(100);
const PREVIEW_PREFETCH_IDLE: Duration = Duration::from_millis(250);
const PREVIEW_MIN_ZOOM: f32 = 1.0;
const PREVIEW_MAX_ZOOM: f32 = 4.0;

impl PhotoPressApp {
    pub(crate) fn update_preview(&mut self, ctx: &egui::Context) {
        let (key_step, favorite_only) = arrow_navigation_delta(ctx);
        if key_step != 0 {
            if favorite_only {
                self.step_favorite(ctx, key_step);
            } else {
                self.step_preview(ctx, key_step);
            }
        }
        if favorite_toggle_pressed(ctx) {
            self.toggle_current_favorite();
        }
        if space_reset_pressed(ctx)
            && let Some(preview) = self.preview.as_mut()
        {
            preview.zoom = PREVIEW_MIN_ZOOM;
            preview.pan = egui::Vec2::ZERO;
        }
        let Some(scan_key) = self.current_scan_key() else {
            self.preview = None;
            self.preview_list = None;
            self.pending_preview_scan = None;
            return;
        };

        let scan_key_matches = self
            .preview_list
            .as_ref()
            .is_some_and(|list| list.scan_key == scan_key);
        if !scan_key_matches {
            if self.pending_preview_scan.as_ref() != Some(&scan_key) {
                self.preview = None;
                self.preview_list = None;
                self.pending_preview = None;
                self.preview_error = None;
                self.thumbnails.list_key = None;
                self.thumbnails.states.clear();
                self.thumbnail_worker.cancel();
                self.thumbnails.generation = self.thumbnails.generation.wrapping_add(1);
                self.thumbnails.timeline_cache = None;
                self.thumbnails.stack_animations = Default::default();
                self.timeline_generation = self.timeline_generation.wrapping_add(1);
                self.preview_generation = self.preview_generation.wrapping_add(1);
                self.preview_scan_generation = self.preview_scan_generation.wrapping_add(1);
                self.preview_prefetch_target = None;
                self.preview_prefetch_key = None;
                self.preview_motion_at = None;
                self.preview_worker.cancel_prefetch();
                self.preview_worker.clear_cache();
                self.pending_preview_scan = Some(scan_key.clone());
                self.preview_scan_worker.send(FolderScanRequest {
                    generation: self.preview_scan_generation,
                    scan_key,
                    options: self.options.clone(),
                    favorites: self.favorites.clone(),
                });
            }
            return;
        }

        let active_watermark = self.active_watermark();
        let watermark_image = active_watermark
            .as_ref()
            .map(|(image, _)| Arc::clone(image));
        let watermark_path = active_watermark.map(|(_, path)| path);

        let Some(list) = self.preview_list.as_mut() else {
            return;
        };
        if list.jobs.is_empty() {
            if list.error.is_none() {
                list.error = Some("No JPG files found to preview.".to_string());
            }
            list.load_failed = true;
            self.preview = None;
            return;
        }
        if self.thumbnails.list_key.as_ref() != Some(&list.scan_key) {
            self.thumbnail_worker.cancel();
            self.thumbnails.generation = self.thumbnails.generation.wrapping_add(1);
            self.thumbnails.list_key = Some(list.scan_key.clone());
            self.thumbnails.states = (0..list.jobs.len()).map(|_| ThumbState::Pending).collect();
            self.thumbnails.last_centered = None;
            self.thumbnails.last_favorites_only = None;
            self.thumbnails.last_scroll_offset = None;
            self.thumbnails.last_scroll_at = None;
            self.thumbnails.immediate_load = true;
        }
        if list.index >= list.jobs.len() {
            list.index = 0;
        }
        let target = list.jobs[list.index].clone();

        let needs_reload = self.preview.as_ref().is_none_or(|preview| {
            preview.path != target || preview.base_exif_mode != self.options.active_exif_mode()
        });
        let render_changed = self.preview.as_ref().is_some_and(|preview| {
            preview.options != self.options || preview.watermark_path != watermark_path
        });
        if !needs_reload && !render_changed {
            return;
        }

        // Decode, render and estimate on a background thread; the UI shows the
        // thumbnail meanwhile.
        if list.load_failed {
            return;
        }
        let request_key = PreviewRequestKey {
            path: target.clone(),
            exif_mode: self.options.active_exif_mode(),
            options: self.options.clone(),
            watermark_path: watermark_path.clone(),
        };
        if self.pending_preview.as_ref() == Some(&request_key) {
            return;
        }
        self.preview_generation = self.preview_generation.wrapping_add(1);
        self.pending_preview = Some(request_key);
        self.preview_worker.send(PreviewRequest {
            generation: self.preview_generation,
            path: target,
            exif_mode: self.options.active_exif_mode(),
            options: self.options.clone(),
            watermark_image,
            watermark_path,
        });
    }

    fn note_preview_motion(&mut self) {
        self.preview_motion_at = Some(Instant::now());
        if self.preview_prefetch_key.take().is_some() {
            self.preview_worker.cancel_prefetch();
        }
    }

    fn update_preview_prefetch(&mut self, ctx: &egui::Context) {
        let target = self.preview_list.as_ref().and_then(|list| {
            list.jobs
                .get(list.index)
                .map(|path| (path.clone(), self.options.active_exif_mode()))
        });
        if self.preview_prefetch_target != target {
            self.preview_prefetch_target = target.clone();
            self.note_preview_motion();
        }
        let Some(target) = target else {
            return;
        };
        if self.pending_preview.is_some()
            || self.pending_preview_scan.is_some()
            || self
                .preview_list
                .as_ref()
                .is_some_and(|list| list.load_failed)
        {
            return;
        }
        if let Some(last) = self.preview_motion_at {
            let elapsed = last.elapsed();
            if elapsed < PREVIEW_PREFETCH_IDLE {
                ctx.request_repaint_after(PREVIEW_PREFETCH_IDLE - elapsed);
                return;
            }
        }
        if self.preview_prefetch_key.as_ref() == Some(&target) {
            return;
        }
        let Some(list) = self.preview_list.as_ref() else {
            return;
        };
        let len = list.jobs.len();
        if len <= 1 {
            return;
        }
        let mut paths: Vec<(PathBuf, ExifMode)> = Vec::new();
        for delta in [-1isize, 1] {
            let neighbor = step_index(list.index, len, delta);
            if neighbor == list.index {
                continue;
            }
            let Some(path) = list.jobs.get(neighbor) else {
                continue;
            };
            let entry = (path.clone(), target.1);
            if !paths.contains(&entry) {
                paths.push(entry);
            }
        }
        if paths.is_empty() {
            return;
        }
        self.preview_worker.prefetch(paths);
        self.preview_prefetch_key = Some(target);
    }

    pub(crate) fn drain_preview_scan_results(&mut self) {
        while let Ok(result) = self.preview_scan_worker.try_recv() {
            if result.generation != self.preview_scan_generation {
                continue;
            }
            if self.pending_preview_scan.as_ref() != Some(&result.scan_key) {
                continue;
            }
            self.pending_preview_scan = None;
            if self.current_scan_key().as_ref() != Some(&result.scan_key) {
                continue;
            }
            let scan_key = result.scan_key;
            let mut timeline_paths = None;
            let preview_list = match result.result {
                Ok(output) => {
                    let failed = vec![false; output.jobs.len()];
                    if !output.jobs.is_empty() {
                        timeline_paths = Some(output.jobs.clone());
                    }
                    PreviewList {
                        scan_key,
                        jobs: output.jobs,
                        index: 0,
                        error: None,
                        load_failed: false,
                        failed,
                        favorite_flags: Arc::new(output.favorite_flags),
                        times: None,
                    }
                }
                Err(error) => PreviewList {
                    scan_key,
                    jobs: Vec::new(),
                    index: 0,
                    error: Some(error),
                    load_failed: true,
                    failed: Vec::new(),
                    favorite_flags: Arc::new(Vec::new()),
                    times: None,
                },
            };
            self.preview_list = Some(preview_list);
            self.thumbnails.timeline_cache = None;
            self.thumbnails.stack_animations = Default::default();
            if let Some(paths) = timeline_paths {
                self.timeline_generation = self.timeline_generation.wrapping_add(1);
                self.timeline_worker.send(TimelineRequest {
                    generation: self.timeline_generation,
                    paths,
                });
            }
        }
    }

    pub(crate) fn drain_timeline_results(&mut self) {
        while let Ok(result) = self.timeline_worker.try_recv() {
            if result.generation != self.timeline_generation {
                continue;
            }
            let Some(list) = self.preview_list.as_mut() else {
                continue;
            };
            list.times = Some(Arc::new(result.times));
            self.thumbnails.timeline_revision = self.thumbnails.timeline_revision.wrapping_add(1);
            self.thumbnails.timeline_cache = None;
            self.thumbnails.stack_animations = Default::default();
        }
    }

    fn current_scan_key(&self) -> Option<PreviewScanKey> {
        if validate_subfolder(self.options.active_subfolder()).is_err() {
            return None;
        }
        let source = self.source_dir.clone()?;
        Some(PreviewScanKey {
            source,
            recursive: self.options.active_recursive(),
            subfolder: self.options.active_subfolder().trim().to_string(),
        })
    }

    pub(crate) fn drain_preview_results(&mut self, ctx: &egui::Context) {
        while let Ok(result) = self.preview_worker.try_recv() {
            if result.generation != self.preview_generation {
                continue;
            }
            self.pending_preview = None;
            let current = self.preview_list.as_ref().and_then(|list| {
                list.jobs
                    .get(list.index)
                    .map(|path| (list.index, path.clone()))
            });
            let Some((index, current_path)) = current else {
                continue;
            };
            if result.path != current_path || result.exif_mode != self.options.active_exif_mode() {
                continue;
            }
            let current_watermark_path = self.active_watermark().map(|(_, path)| path);
            if result.options != self.options || result.watermark_path != current_watermark_path {
                continue;
            }

            match result.result {
                Ok(rendered) => {
                    let (zoom, pan) = self
                        .preview
                        .as_ref()
                        .filter(|preview| {
                            preview.path == result.path
                                && preview.base_exif_mode == result.exif_mode
                        })
                        .map_or((1.0, egui::Vec2::ZERO), |preview| {
                            (preview.zoom, preview.pan)
                        });
                    let texture =
                        ctx.load_texture("preview", rendered.color, egui::TextureOptions::LINEAR);
                    self.preview = Some(Preview {
                        path: result.path,
                        original_width: rendered.original_width,
                        original_height: rendered.original_height,
                        original_bytes: rendered.original_bytes,
                        captured_at: rendered.captured_at,
                        base_exif_mode: result.exif_mode,
                        options: result.options,
                        watermark_path: result.watermark_path,
                        estimated_bytes: rendered.estimated_bytes,
                        texture,
                        zoom,
                        pan,
                    });
                    self.preview_error = None;
                    if let Some(list) = self.preview_list.as_mut() {
                        list.error = None;
                    }
                }
                Err(error) => {
                    self.preview_error = Some(format!("{}: {error}", result.path.display()));
                    self.preview = None;
                    if let Some(list) = self.preview_list.as_mut() {
                        if let Some(failed) = list.failed.get_mut(index) {
                            *failed = true;
                        }
                        list.error = self.preview_error.clone();
                        let len = list.jobs.len();
                        let next =
                            (1..len)
                                .map(|offset| (index + offset) % len)
                                .find(|candidate| {
                                    !list.failed.get(*candidate).copied().unwrap_or(true)
                                });
                        match next {
                            Some(next_index) => {
                                list.index = next_index;
                                list.load_failed = false;
                            }
                            None => list.load_failed = true,
                        }
                    }
                }
            }
        }
    }

    pub(crate) fn current_preview(&self) -> Option<&Preview> {
        let list = self.preview_list.as_ref()?;
        let target = list.jobs.get(list.index)?;
        let preview = self.preview.as_ref()?;
        if preview.path == *target && preview.base_exif_mode == self.options.active_exif_mode() {
            Some(preview)
        } else {
            None
        }
    }

    /// Estimated output size of the previewed photo and its original size on
    /// disk, used to extrapolate the folder total before processing.
    pub(crate) fn preview_estimate(&self) -> Option<(u64, u64)> {
        if !self.options.compression.compression_enabled {
            return None;
        }
        let preview = self.current_preview()?;
        let estimated = preview.estimated_bytes?;
        let original_size = preview.original_bytes?;
        if estimated == 0 || original_size == 0 {
            return None;
        }
        Some((estimated, original_size))
    }

    pub(crate) fn drain_thumbnails(&mut self, ctx: &egui::Context) {
        const MAX_THUMBNAILS_PER_FRAME: usize = 8;
        let mut processed = 0;
        while processed < MAX_THUMBNAILS_PER_FRAME {
            let Ok(result) = self.thumbnail_worker.try_recv() else {
                break;
            };
            processed += 1;
            if result.generation != self.thumbnails.generation {
                continue;
            }
            let Some(state) = self.thumbnails.states.get_mut(result.index) else {
                continue;
            };
            match result.image {
                Ok(color) => {
                    let texture = ctx.load_texture(
                        format!("thumb-{}", result.index),
                        color,
                        egui::TextureOptions::LINEAR,
                    );
                    *state = ThumbState::Ready(texture);
                }
                Err(_) => *state = ThumbState::Failed,
            }
        }
        if processed == MAX_THUMBNAILS_PER_FRAME {
            ctx.request_repaint();
        }
    }

    fn select_preview(&mut self, ctx: &egui::Context, index: usize) {
        let Some(list) = &mut self.preview_list else {
            return;
        };
        if index >= list.jobs.len() {
            return;
        }
        list.index = index;
        list.load_failed = false;
        list.error = None;
        ctx.request_repaint();
    }

    fn thumbnail_strip(&mut self, ui: &mut egui::Ui, current: usize, len: usize) {
        let ctx = ui.ctx().clone();
        let mut clicked = None;
        let mut favorite_toggled = None;
        let mut visible_items: Vec<(usize, f32)> = Vec::new();
        let generation = self.thumbnails.generation;
        let filter_favorites = self.options.filter.filter_favorites_enabled;
        let favorites_only = ui.input(|input| input.modifiers.command);
        if self.thumbnails.last_favorites_only != Some(favorites_only) {
            self.thumbnails.last_favorites_only = Some(favorites_only);
            self.thumbnails.last_centered = None;
            self.thumbnails.last_scroll_offset = None;
        }
        let favorite_flags = self
            .preview_list
            .as_ref()
            .map(|list| Arc::clone(&list.favorite_flags))
            .unwrap_or_else(|| Arc::new(Vec::new()));
        let filtered_indices = favorites_only
            .then(|| visible_thumbnail_indices(len, favorite_flags.as_slice(), current, true));
        let total = filtered_indices.as_ref().map_or(len, Vec::len);
        let current_pos = if favorites_only {
            filtered_indices
                .as_ref()
                .and_then(|indices| indices.iter().position(|&index| index == current))
        } else {
            (current < len).then_some(current)
        };
        let timeline_snapshot =
            self.timeline_snapshot(len, current, favorites_only, filter_favorites);
        let mut ruler_clicked = None;
        let content_height = RULER_HEIGHT + RULER_GAP + THUMB_DISPLAY;
        let thumbs_offset_y = RULER_HEIGHT + RULER_GAP;

        let output = egui::ScrollArea::horizontal()
            .id_salt(("thumbnail-strip", generation))
            .max_height(TIMELINE_SECTION_HEIGHT)
            .auto_shrink([false, false])
            .show_viewport(ui, |ui, viewport| {
                let origin = ui.cursor().min;
                let total_width = if total == 0 {
                    0.0
                } else {
                    total as f32 * THUMB_STRIDE - THUMB_GAP
                };
                ui.allocate_space(egui::vec2(total_width, content_height));

                ruler_clicked = paint_timeline_ruler(
                    ui,
                    origin,
                    viewport,
                    total_width,
                    timeline_snapshot.as_ref(),
                    current,
                    THUMB_STRIDE,
                    THUMB_DISPLAY,
                    &mut self.thumbnails.stack_animations,
                    true,
                );

                let thumbs_origin = origin + egui::vec2(0.0, thumbs_offset_y);
                if let Some(pos) = current_pos
                    && self.thumbnails.last_centered != Some(current)
                {
                    let rect = egui::Rect::from_min_size(
                        thumbs_origin + egui::vec2(pos as f32 * THUMB_STRIDE, 0.0),
                        egui::vec2(THUMB_DISPLAY, THUMB_DISPLAY),
                    );
                    ui.scroll_to_rect(rect, Some(egui::Align::Center));
                    self.thumbnails.last_centered = Some(current);
                }

                let range = visible_thumbnail_range(viewport, total, THUMB_STRIDE);
                if range.is_empty() {
                    return;
                }
                let visible_rect = egui::Rect::from_min_size(
                    thumbs_origin + egui::vec2(range.start as f32 * THUMB_STRIDE, 0.0),
                    egui::vec2(
                        (range.end - range.start) as f32 * THUMB_STRIDE - THUMB_GAP,
                        THUMB_DISPLAY,
                    ),
                );
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(visible_rect)
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = THUMB_GAP;
                        for pos in range {
                            let index = filtered_indices
                                .as_ref()
                                .map_or(pos, |indices| indices[pos]);
                            let (rect, response) = ui.allocate_exact_size(
                                egui::vec2(THUMB_DISPLAY, THUMB_DISPLAY),
                                egui::Sense::click(),
                            );
                            let marker_hit = egui::Rect::from_min_max(
                                egui::pos2(
                                    rect.max.x - FAVORITE_MARKER_SIZE,
                                    rect.max.y - FAVORITE_MARKER_SIZE,
                                ),
                                rect.max,
                            );
                            if ui.is_rect_visible(rect) {
                                visible_items.push((index, rect.center().x));
                            }

                            let painter = ui.painter();
                            let favorite = favorite_flags.get(index).copied().unwrap_or(false);
                            let pointer_pos = response.hover_pos();
                            let marker_hovered =
                                pointer_pos.is_some_and(|pos| marker_hit.contains(pos));

                            painter.rect_filled(rect, egui::CornerRadius::ZERO, COLOR_SURFACE_DARK);
                            if let Some(ThumbState::Ready(texture)) =
                                self.thumbnails.states.get(index)
                            {
                                painter.image(
                                    texture.id(),
                                    rect,
                                    egui::Rect::from_min_max(
                                        egui::pos2(0.0, 0.0),
                                        egui::pos2(1.0, 1.0),
                                    ),
                                    Color32::WHITE,
                                );
                            }
                            if filter_favorites && !favorite {
                                painter.rect_filled(
                                    rect,
                                    egui::CornerRadius::ZERO,
                                    Color32::from_rgba_unmultiplied(0, 0, 0, 140),
                                );
                            }

                            let is_current = index == current;
                            let thumb_hovered = pointer_pos.is_some_and(|pos| rect.contains(pos));
                            let (stroke_color, stroke_width) = if is_current {
                                (COLOR_ACCENT, 2.0)
                            } else if thumb_hovered {
                                (COLOR_LABEL, 1.0)
                            } else {
                                (COLOR_BORDER, 1.0)
                            };
                            painter.rect_stroke(
                                rect,
                                egui::CornerRadius::ZERO,
                                egui::Stroke::new(stroke_width, stroke_color),
                                egui::StrokeKind::Inside,
                            );

                            let marker_points = [
                                egui::pos2(rect.max.x - FAVORITE_MARKER_SIZE, rect.max.y),
                                rect.max,
                                egui::pos2(rect.max.x, rect.max.y - FAVORITE_MARKER_SIZE),
                            ];
                            if favorite {
                                painter.add(egui::Shape::convex_polygon(
                                    marker_points.to_vec(),
                                    COLOR_ACCENT,
                                    egui::Stroke::NONE,
                                ));
                            } else if marker_hovered {
                                painter.add(egui::Shape::convex_polygon(
                                    marker_points.to_vec(),
                                    Color32::TRANSPARENT,
                                    egui::Stroke::new(1.0, COLOR_LABEL),
                                ));
                            }

                            if marker_hovered {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if response.clicked() {
                                if response
                                    .interact_pointer_pos()
                                    .is_some_and(|pos| marker_hit.contains(pos))
                                {
                                    favorite_toggled = Some(index);
                                } else {
                                    clicked = Some(index);
                                }
                            }
                        }
                    },
                );
            });

        let offset_x = output.state.unclamped_offset().x;
        let moved = self
            .thumbnails
            .last_scroll_offset
            .is_some_and(|previous| (previous - offset_x).abs() > 0.01);
        self.thumbnails.last_scroll_offset = Some(offset_x);

        if moved {
            self.thumbnails.last_scroll_at = Some(Instant::now());
            self.thumbnails.immediate_load = false;
            self.cancel_thumbnail_loads();
            self.note_preview_motion();
        }

        let idle = self
            .thumbnails
            .last_scroll_at
            .is_none_or(|last| last.elapsed() >= THUMB_IDLE_DELAY);
        if !moved && (self.thumbnails.immediate_load || idle) {
            self.thumbnails.immediate_load = false;
            let viewport_center_x = output.inner_rect.center().x;
            order_center_out(&mut visible_items, viewport_center_x);
            let visible_order: Vec<usize> = visible_items.iter().map(|(index, _)| *index).collect();
            self.request_thumbnails(&visible_order);

            // While idle and with the visible thumbnails done, fill the rest of
            // the strip with the coarse 1-in-8 and then 1-in-4 patterns.
            let visible_busy = visible_order.iter().any(|&index| {
                matches!(
                    self.thumbnails.states.get(index),
                    Some(ThumbState::Pending | ThumbState::Loading)
                )
            });
            if !visible_busy {
                let prefetch = auto_prefetch_plan(len, |index| {
                    thumb_progress(self.thumbnails.states.get(index))
                });
                self.request_thumbnails(&prefetch);
            }
        } else if let Some(last) = self.thumbnails.last_scroll_at {
            let elapsed = last.elapsed();
            if elapsed < THUMB_IDLE_DELAY {
                ctx.request_repaint_after(THUMB_IDLE_DELAY - elapsed);
            }
        }

        if let Some(index) = clicked.or(ruler_clicked) {
            self.select_preview(&ctx, index);
        }
        if let Some(index) = favorite_toggled {
            self.toggle_favorite(index);
        }
    }

    fn timeline_snapshot(
        &mut self,
        len: usize,
        current: usize,
        favorites_only: bool,
        filter_favorites: bool,
    ) -> Option<TimelineSnapshot> {
        let list = self.preview_list.as_ref()?;
        let times = list.times.as_ref()?;
        let key = TimelineCacheKey {
            generation: self.thumbnails.generation,
            timeline_revision: self.thumbnails.timeline_revision,
            favorites_only,
            filter_favorites,
            current_key: if favorites_only || filter_favorites {
                current
            } else {
                usize::MAX
            },
        };
        if let Some(cache) = &self.thumbnails.timeline_cache
            && cache.key == key
        {
            return Some(cache.snapshot.clone());
        }

        let folder_labels: Vec<Option<String>> = (0..len)
            .map(|original| {
                relative_folder(
                    &list.scan_key.source,
                    list.jobs.get(original).map(|path| path.as_path()),
                )
            })
            .collect();
        let snapshot = build_timeline_snapshot(
            len,
            current,
            list.favorite_flags.as_slice(),
            favorites_only,
            filter_favorites,
            times,
            &folder_labels,
        );
        self.thumbnails.timeline_cache = Some(TimelineCache {
            key,
            snapshot: snapshot.clone(),
        });
        Some(snapshot)
    }

    fn request_thumbnails(&mut self, ordered: &[usize]) {
        for &index in ordered {
            if !matches!(self.thumbnails.states.get(index), Some(ThumbState::Pending)) {
                continue;
            }
            let Some(path) = self
                .preview_list
                .as_ref()
                .and_then(|list| list.jobs.get(index))
                .cloned()
            else {
                continue;
            };
            if let Some(state) = self.thumbnails.states.get_mut(index) {
                *state = ThumbState::Loading;
            }
            self.thumbnail_worker.send(ThumbnailRequest {
                generation: self.thumbnails.generation,
                index,
                path,
            });
        }
    }

    fn cancel_thumbnail_loads(&mut self) {
        self.thumbnail_worker.cancel();
        for state in &mut self.thumbnails.states {
            if matches!(state, ThumbState::Loading) {
                *state = ThumbState::Pending;
            }
        }
    }

    pub(crate) fn step_preview(&mut self, ctx: &egui::Context, delta: isize) {
        let Some(list) = &mut self.preview_list else {
            return;
        };
        if list.jobs.is_empty() {
            return;
        }
        list.index = step_index(list.index, list.jobs.len(), delta);
        list.load_failed = false;
        list.error = None;
        ctx.request_repaint();
    }

    pub(crate) fn step_favorite(&mut self, ctx: &egui::Context, delta: isize) {
        let Some(list) = self.preview_list.as_ref() else {
            return;
        };
        let len = list.jobs.len();
        if len == 0 || delta == 0 {
            return;
        }
        let favorites = Arc::clone(&list.favorite_flags);
        let mut target = list.index.min(len - 1);
        for _ in 0..delta.unsigned_abs() {
            let Some(next) = next_favorite_index(favorites.as_slice(), target, delta) else {
                return;
            };
            target = next;
        }
        let Some(list) = self.preview_list.as_mut() else {
            return;
        };
        if list.index == target {
            return;
        }
        list.index = target;
        list.load_failed = false;
        list.error = None;
        ctx.request_repaint();
    }

    pub(crate) fn toggle_current_favorite(&mut self) {
        let Some(index) = self.preview_list.as_ref().map(|list| list.index) else {
            return;
        };
        self.toggle_favorite(index);
    }

    fn toggle_favorite(&mut self, index: usize) {
        let Some(list) = self.preview_list.as_ref() else {
            return;
        };
        let root = list.scan_key.source.clone();
        let Some(path) = list.jobs.get(index).cloned() else {
            return;
        };
        let marked = self.favorites.toggle(&root, &path);
        if let Some(list) = self.preview_list.as_mut() {
            let flags = Arc::make_mut(&mut list.favorite_flags);
            if let Some(flag) = flags.get_mut(index) {
                *flag = marked;
            }
        }
        self.thumbnails.timeline_cache = None;
        self.thumbnails.stack_animations = Default::default();
        self.favorites.save();
        if marked {
            self.set_filter_favorites(true);
        } else {
            self.refresh_count();
        }
    }

    pub(crate) fn preview_section(&mut self, ui: &mut egui::Ui) {
        egui::Frame::group(ui.style())
            .fill(Color32::from_rgb(20, 22, 25))
            .show(ui, |ui| {
                let full_width = ui.available_width();
                let full_height = ui.available_height();
                ui.set_width(full_width);
                ui.set_min_height(full_height);

                let nav = self
                    .preview_list
                    .as_ref()
                    .map(|list| (list.index, list.jobs.len()))
                    .filter(|(_, len)| *len > 0);

                if let Some((index, len)) = nav {
                    let favorites_only = ui.input(|input| input.modifiers.command);
                    let counter = if favorites_only {
                        let favorites = self
                            .preview_list
                            .as_ref()
                            .map_or(&[][..], |list| list.favorite_flags.as_slice());
                        favorite_counter(index, favorites)
                    } else {
                        format!("{} / {}", index + 1, len)
                    };
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let favorite_modifier = if cfg!(target_os = "macos") {
                                "⌘"
                            } else {
                                "Ctrl"
                            };
                            if ui
                                .button("→")
                                .on_hover_text(format!(
                                    "Next photo ({favorite_modifier}+→ next favorite)"
                                ))
                                .clicked()
                            {
                                self.step_preview(ui.ctx(), 1);
                            }
                            ui.label(counter);
                            if ui
                                .button("←")
                                .on_hover_text(format!(
                                    "Previous photo ({favorite_modifier}+← previous favorite)"
                                ))
                                .clicked()
                            {
                                self.step_preview(ui.ctx(), -1);
                            }
                            let strip_width = ui.available_width();
                            if strip_width > THUMB_DISPLAY {
                                ui.allocate_ui_with_layout(
                                    egui::vec2(strip_width, TIMELINE_SECTION_HEIGHT),
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        self.thumbnail_strip(ui, index, len);
                                    },
                                );
                            }
                        });
                    });
                }
                ui.add_space(4.0);

                const PREVIEW_FOOTER_HEIGHT: f32 = 22.0;
                let max_width = ui.available_width();
                let max_height = (ui.available_height() - PREVIEW_FOOTER_HEIGHT).max(80.0);
                let mut footer: Option<String> = None;
                if self.current_preview().is_some() {
                    let (viewport_rect, response) = ui.allocate_exact_size(
                        egui::vec2(max_width, max_height),
                        egui::Sense::click_and_drag(),
                    );
                    let latest_pointer = ui.ctx().pointer_latest_pos();
                    let pointer_in_view = latest_pointer.filter(|pos| viewport_rect.contains(*pos));
                    let zoom_delta = ui.input(|input| input.zoom_delta());
                    let scroll_delta = ui.input(|input| input.smooth_scroll_delta());
                    let drag_delta = response.drag_delta();

                    if let Some(preview) = self.preview.as_mut() {
                        let texture_size = preview.texture.resolution_vec2();
                        if texture_size.x > 0.0 && texture_size.y > 0.0 {
                            // Fit the photo inside the viewport while keeping its aspect ratio.
                            let scale =
                                (max_width / texture_size.x).min(max_height / texture_size.y);
                            let fitted_size = texture_size * scale;

                            if response.dragged_by(egui::PointerButton::Primary) {
                                preview.pan += drag_delta;
                            }
                            if pointer_in_view.is_some()
                                && let Some(pan) = scroll_preview_pan(
                                    preview.zoom,
                                    preview.pan,
                                    scroll_delta,
                                    viewport_rect.size(),
                                    fitted_size,
                                )
                            {
                                preview.pan = pan;
                                ui.input_mut(|input| input.smooth_scroll_delta = egui::Vec2::ZERO);
                            }
                            let zoom_allowed =
                                latest_pointer.is_none_or(|pos| viewport_rect.contains(pos));
                            if zoom_allowed && (zoom_delta - 1.0).abs() > f32::EPSILON {
                                let anchor = pointer_in_view.unwrap_or(viewport_rect.center());
                                zoom_preview_around(
                                    &mut preview.zoom,
                                    &mut preview.pan,
                                    zoom_delta,
                                    anchor,
                                    viewport_rect,
                                    fitted_size,
                                );
                            }

                            let scaled_size = fitted_size * preview.zoom;
                            preview.pan =
                                clamp_preview_pan(preview.pan, viewport_rect.size(), scaled_size);
                            let image_rect = egui::Rect::from_center_size(
                                viewport_rect.center() + preview.pan,
                                scaled_size,
                            );
                            ui.painter().with_clip_rect(viewport_rect).image(
                                preview.texture.id(),
                                image_rect,
                                egui::Rect::from_min_max(
                                    egui::pos2(0.0, 0.0),
                                    egui::pos2(1.0, 1.0),
                                ),
                                Color32::WHITE,
                            );

                            if pointer_in_view.is_some() && preview.zoom > PREVIEW_MIN_ZOOM {
                                ui.ctx().set_cursor_icon(if response.dragged() {
                                    egui::CursorIcon::Grabbing
                                } else {
                                    egui::CursorIcon::Grab
                                });
                            }

                            let details = preview_details(
                                &preview.path,
                                preview.captured_at,
                                preview.original_bytes,
                            );
                            footer = Some(format!(
                                "{} — {} — preview scaled down — zoom {:.0}%",
                                preview.path.display(),
                                details,
                                preview.zoom * 100.0,
                            ));
                        }
                    }
                } else if let Some(list) = self
                    .preview_list
                    .as_ref()
                    .filter(|list| !list.jobs.is_empty())
                {
                    let index = list.index.min(list.jobs.len() - 1);
                    if let Some(path) = list.jobs.get(index) {
                        let mut shown_thumbnail = false;
                        if let Some(ThumbState::Ready(texture)) = self.thumbnails.states.get(index)
                        {
                            let (viewport_rect, _) = ui.allocate_exact_size(
                                egui::vec2(max_width, max_height),
                                egui::Sense::hover(),
                            );
                            let texture_size = texture.resolution_vec2();
                            let scale =
                                (max_width / texture_size.x).min(max_height / texture_size.y);
                            let image_rect = egui::Rect::from_center_size(
                                viewport_rect.center(),
                                texture_size * scale,
                            );
                            ui.painter().with_clip_rect(viewport_rect).image(
                                texture.id(),
                                image_rect,
                                egui::Rect::from_min_max(
                                    egui::pos2(0.0, 0.0),
                                    egui::pos2(1.0, 1.0),
                                ),
                                Color32::WHITE,
                            );
                            shown_thumbnail = true;
                        }
                        if !shown_thumbnail {
                            if let Some(error) = &self.preview_error {
                                ui.colored_label(COLOR_ERROR, error);
                            } else {
                                ui.label(muted("Loading preview…"));
                            }
                        }
                        footer = Some(format!("{} — loading…", path.display()));
                    }
                } else if let Some(error) = self
                    .preview_list
                    .as_ref()
                    .and_then(|list| list.error.as_deref())
                {
                    ui.colored_label(COLOR_ERROR, error);
                } else if self.pending_preview_scan.is_some() {
                    ui.label(muted("Scanning folder…"));
                } else {
                    ui.label(
                        RichText::new("Choose a folder and a watermark image to see a preview.")
                            .weak(),
                    );
                }

                if let Some(text) = footer {
                    let spacer = (ui.available_height() - PREVIEW_FOOTER_HEIGHT).max(0.0);
                    ui.add_space(spacer);
                    ui.label(RichText::new(text).weak().small());
                }
            });
        self.update_preview_prefetch(ui.ctx());
    }
}

fn preview_details(
    path: &Path,
    captured_at: Option<PhotoTime>,
    original_bytes: Option<u64>,
) -> String {
    let mut parts = Vec::new();
    if let Some(time) = captured_at {
        parts.push(format!("{}, {}", time.format_date(), time.format_time()));
    }
    if let Some(bytes) = original_bytes {
        parts.push(format_bytes(bytes));
    }
    let format = path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_uppercase)
        .unwrap_or_else(|| "JPG".to_string());
    parts.push(format);
    parts.join(" · ")
}

fn build_timeline_snapshot(
    len: usize,
    current: usize,
    favorite_flags: &[bool],
    favorites_only: bool,
    filter_favorites: bool,
    times: &[Option<PhotoTime>],
    folder_labels: &[Option<String>],
) -> TimelineSnapshot {
    let display_indices: Vec<usize> = if favorites_only {
        visible_thumbnail_indices(len, favorite_flags, current, true)
    } else {
        (0..len).collect()
    };
    let mut entries = Vec::new();
    let mut originals = Vec::new();
    let mut display_positions = Vec::new();
    for (pos, &original) in display_indices.iter().enumerate() {
        let eligible = !filter_favorites
            || favorites_only
            || favorite_flags.get(original).copied().unwrap_or(false)
            || original == current;
        if !eligible {
            continue;
        }
        entries.push(TimelineEntry {
            timestamp: times.get(original).copied().flatten(),
            folder: folder_labels
                .get(original)
                .and_then(|label| label.as_deref()),
        });
        originals.push(original);
        display_positions.push(pos);
    }
    let bursts = detect_bursts(&entries, BURST_GAP_SECONDS);
    let markers: Vec<TimelineMarker> = bursts
        .into_iter()
        .map(|burst| TimelineMarker {
            display_pos: display_positions[burst.start],
            original_index: originals[burst.start],
            burst_range: burst.start..burst.end,
            start_time: burst.start_time,
            end_time: burst.end_time,
            day_start: burst.day_start,
            folder_start: burst.folder_start,
            folder: entries[burst.start].folder.map(str::to_owned),
            count: burst.end - burst.start,
        })
        .collect();
    TimelineSnapshot {
        markers: Arc::new(markers),
        eligible_originals: Arc::new(originals),
    }
}

fn relative_folder(source: &Path, path: Option<&Path>) -> Option<String> {
    let relative = path?.strip_prefix(source).ok()?;
    let folder = relative.parent()?;
    let label = folder.to_string_lossy().replace('\\', "/");
    (!label.is_empty()).then_some(label)
}

/// Keeps the image centered along any axis where it fits, and prevents the
/// edges from leaving gaps inside the viewport when zoomed in.
fn clamp_preview_pan(
    pan: egui::Vec2,
    viewport_size: egui::Vec2,
    scaled_size: egui::Vec2,
) -> egui::Vec2 {
    let max = ((scaled_size - viewport_size) * 0.5).max(egui::Vec2::ZERO);
    egui::vec2(pan.x.clamp(-max.x, max.x), pan.y.clamp(-max.y, max.y))
}

/// Pans the zoomed image following a trackpad two-finger scroll. Returns
/// `None` when the image is fitted and there is nothing to pan.
fn scroll_preview_pan(
    zoom: f32,
    pan: egui::Vec2,
    scroll_delta: egui::Vec2,
    viewport_size: egui::Vec2,
    fitted_size: egui::Vec2,
) -> Option<egui::Vec2> {
    if zoom <= PREVIEW_MIN_ZOOM || scroll_delta == egui::Vec2::ZERO {
        return None;
    }
    Some(clamp_preview_pan(
        pan + scroll_delta,
        viewport_size,
        fitted_size * zoom,
    ))
}

/// Applies a zoom factor while keeping the content under `anchor` fixed.
fn zoom_preview_around(
    zoom: &mut f32,
    pan: &mut egui::Vec2,
    factor: f32,
    anchor: egui::Pos2,
    viewport_rect: egui::Rect,
    fitted_size: egui::Vec2,
) {
    let old_zoom = *zoom;
    let new_zoom = (old_zoom * factor).clamp(PREVIEW_MIN_ZOOM, PREVIEW_MAX_ZOOM);
    let anchor_offset = anchor - viewport_rect.center();
    let ratio = new_zoom / old_zoom;
    let anchored = anchor_offset - (anchor_offset - *pan) * ratio;
    *zoom = new_zoom;
    *pan = clamp_preview_pan(anchored, viewport_rect.size(), fitted_size * new_zoom);
}

/// Range of thumbnail positions intersecting `viewport` (content-relative),
/// with a one-item margin on each side so partially visible items are included.
fn visible_thumbnail_range(
    viewport: egui::Rect,
    total: usize,
    stride: f32,
) -> std::ops::Range<usize> {
    if total == 0 || stride <= 0.0 {
        return 0..0;
    }
    let start = ((viewport.min.x / stride).floor().max(0.0) as usize)
        .saturating_sub(1)
        .min(total);
    let end = (((viewport.max.x / stride).ceil().max(0.0) as usize) + 1)
        .saturating_add(1)
        .min(total);
    start..end.max(start)
}

/// Orders visible items from the viewport center outwards.
fn order_center_out(visible: &mut [(usize, f32)], viewport_center_x: f32) {
    visible.sort_by(|a, b| {
        (a.1 - viewport_center_x)
            .abs()
            .total_cmp(&(b.1 - viewport_center_x).abs())
            .then(a.0.cmp(&b.0))
    });
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ThumbProgress {
    Pending,
    Loading,
    Done,
}

fn thumb_progress(state: Option<&ThumbState>) -> ThumbProgress {
    match state {
        Some(ThumbState::Pending) => ThumbProgress::Pending,
        Some(ThumbState::Loading) => ThumbProgress::Loading,
        _ => ThumbProgress::Done,
    }
}

/// Next background batch to load while the strip is idle: first one in every
/// 8 photos, then the midpoints (one in every 4), and finally the last photo
/// if it is not covered by the pattern. Each phase waits for the previous one
/// to finish before dispatching.
fn auto_prefetch_plan(len: usize, progress: impl Fn(usize) -> ThumbProgress) -> Vec<usize> {
    if len == 0 {
        return Vec::new();
    }
    let phases = [
        (0..len).step_by(8).collect::<Vec<_>>(),
        (4..len).step_by(8).collect::<Vec<_>>(),
    ];
    for phase in &phases {
        if phase
            .iter()
            .any(|&index| progress(index) == ThumbProgress::Loading)
        {
            return Vec::new();
        }
        let pending: Vec<usize> = phase
            .iter()
            .copied()
            .filter(|&index| progress(index) == ThumbProgress::Pending)
            .collect();
        if !pending.is_empty() {
            return pending;
        }
    }
    let last = len - 1;
    if progress(last) == ThumbProgress::Pending {
        vec![last]
    } else {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use eframe::egui;

    use super::{
        ThumbProgress, arrow_navigation_delta, auto_prefetch_plan, build_timeline_snapshot,
        clamp_preview_pan, favorite_counter, favorite_toggle_pressed, next_favorite_index,
        order_center_out, preview_details, scroll_preview_pan, space_reset_pressed,
        visible_thumbnail_indices, visible_thumbnail_range, zoom_preview_around,
    };
    use crate::domain::timeline::PhotoTime;

    fn approx(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn preview_details_formats_date_size_and_format() {
        let time = PhotoTime::new(2026, 11, 6, 9, 20, 30).unwrap();
        assert_eq!(
            preview_details(Path::new("/photos/photo.JPEG"), Some(time), Some(1536)),
            "Nov 6, 2026, 9:20 am · 1.5 KB · JPEG"
        );
        assert_eq!(
            preview_details(Path::new("/photos/photo.jpg"), None, None),
            "JPG"
        );
    }

    #[test]
    fn zoom_preview_keeps_pointer_anchored_and_respects_limits() {
        let viewport = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0));
        let fitted = egui::vec2(800.0, 400.0);
        let anchor = egui::pos2(600.0, 300.0);
        let mut zoom = 1.0;
        let mut pan = egui::Vec2::ZERO;

        zoom_preview_around(&mut zoom, &mut pan, 2.0, anchor, viewport, fitted);
        assert!(approx(zoom, 2.0));
        assert!(approx(pan.x, -200.0));
        assert!(approx(pan.y, 0.0));
        let before = (anchor - viewport.center()) / fitted;
        let after = (anchor - (viewport.center() + pan)) / (fitted * zoom);
        assert!(approx(before.x, after.x));
        assert!(approx(before.y, after.y));

        zoom_preview_around(&mut zoom, &mut pan, 10.0, anchor, viewport, fitted);
        assert!(approx(zoom, 4.0));
        assert!(pan.x.abs() <= 1200.0 + 1e-3);
        assert!(pan.y.abs() <= 500.0 + 1e-3);

        zoom_preview_around(&mut zoom, &mut pan, 0.01, anchor, viewport, fitted);
        assert!(approx(zoom, 1.0));
        assert_eq!(pan, egui::Vec2::ZERO);
    }

    #[test]
    fn clamp_preview_pan_centers_fitted_image_and_bounds_zoomed_image() {
        let viewport = egui::vec2(800.0, 600.0);

        let fitted = clamp_preview_pan(egui::vec2(50.0, -50.0), viewport, egui::vec2(800.0, 400.0));
        assert_eq!(fitted, egui::Vec2::ZERO);

        let zoomed = clamp_preview_pan(
            egui::vec2(2000.0, -2000.0),
            viewport,
            egui::vec2(1600.0, 1200.0),
        );
        assert_eq!(zoomed, egui::vec2(400.0, -300.0));
    }

    #[test]
    fn visible_thumbnail_range_limits_work_to_the_viewport() {
        let viewport = egui::Rect::from_min_max(egui::pos2(360.0, 0.0), egui::pos2(720.0, 38.0));
        // Stride 36: positions 10 covers 360..396 and 19 covers 684..720, plus
        // the one-item margin on each side.
        assert_eq!(visible_thumbnail_range(viewport, 100, 36.0), 9..22);
        assert_eq!(visible_thumbnail_range(viewport, 10, 36.0), 9..10);
        assert_eq!(visible_thumbnail_range(viewport, 0, 36.0), 0..0);
        assert!(visible_thumbnail_range(egui::Rect::NOTHING, 100, 36.0).is_empty());
    }

    #[test]
    fn center_out_order_loads_center_items_first() {
        let mut items = [(0, 10.0), (1, 50.0), (2, 90.0), (3, 130.0), (4, 170.0)];
        order_center_out(&mut items, 100.0);
        let order: Vec<usize> = items.iter().map(|(index, _)| *index).collect();
        assert_eq!(order, vec![2, 3, 1, 4, 0]);
    }

    fn key_input(key: egui::Key, modifiers: egui::Modifiers) -> egui::RawInput {
        egui::RawInput {
            events: vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            }],
            ..Default::default()
        }
    }

    fn arrow_input(key: egui::Key) -> egui::RawInput {
        key_input(key, egui::Modifiers::NONE)
    }

    #[test]
    fn arrow_keys_navigate_preview() {
        let ctx = egui::Context::default();
        let mut delta = 0;
        let mut favorite_only = false;
        let mut output = ctx.run_pass(arrow_input(egui::Key::ArrowRight), |ctx| {
            (delta, favorite_only) = arrow_navigation_delta(ctx);
        });
        output.textures_delta.clear();
        assert_eq!(delta, 1);
        assert!(!favorite_only);

        let mut delta = 0;
        let mut favorite_only = false;
        let mut output = ctx.run_pass(arrow_input(egui::Key::ArrowLeft), |ctx| {
            (delta, favorite_only) = arrow_navigation_delta(ctx);
        });
        output.textures_delta.clear();
        assert_eq!(delta, -1);
        assert!(!favorite_only);
    }

    #[test]
    fn command_arrow_keys_navigate_favorites_only() {
        let ctx = egui::Context::default();
        let mut delta = 0;
        let mut favorite_only = false;
        let mut output = ctx.run_pass(
            key_input(egui::Key::ArrowRight, egui::Modifiers::COMMAND),
            |ctx| {
                (delta, favorite_only) = arrow_navigation_delta(ctx);
            },
        );
        output.textures_delta.clear();
        assert_eq!(delta, 1);
        assert!(favorite_only);

        let mut delta = 0;
        let mut favorite_only = false;
        let mut output = ctx.run_pass(
            key_input(egui::Key::ArrowLeft, egui::Modifiers::COMMAND),
            |ctx| {
                (delta, favorite_only) = arrow_navigation_delta(ctx);
            },
        );
        output.textures_delta.clear();
        assert_eq!(delta, -1);
        assert!(favorite_only);

        let mut delta = 0;
        let mut favorite_only = true;
        let mut output = ctx.run_pass(egui::RawInput::default(), |ctx| {
            (delta, favorite_only) = arrow_navigation_delta(ctx);
        });
        output.textures_delta.clear();
        assert_eq!(delta, 0);
        assert!(!favorite_only);
    }

    #[test]
    fn visible_thumbnails_collapse_to_favorites_while_modifier_is_held() {
        let favorites = [false, true, false, true, false];
        assert_eq!(
            visible_thumbnail_indices(5, &favorites, 2, false),
            vec![0, 1, 2, 3, 4]
        );
        assert_eq!(
            visible_thumbnail_indices(5, &favorites, 2, true),
            vec![1, 2, 3]
        );
        assert_eq!(
            visible_thumbnail_indices(5, &favorites, 1, true),
            vec![1, 3]
        );
        assert_eq!(visible_thumbnail_indices(5, &[false; 5], 2, true), vec![2]);
    }

    #[test]
    fn favorite_counter_reports_rank_among_favorites() {
        let favorites = [false, true, false, true, false];
        assert_eq!(favorite_counter(1, &favorites), "1 / 2");
        assert_eq!(favorite_counter(3, &favorites), "2 / 2");
        assert_eq!(favorite_counter(2, &favorites), "0 / 2");
        assert_eq!(favorite_counter(0, &[false; 4]), "0 / 0");
    }

    #[test]
    fn next_favorite_index_skips_non_favorites_and_wraps() {
        let favorites = [false, true, false, true, false];
        assert_eq!(next_favorite_index(&favorites, 0, 1), Some(1));
        assert_eq!(next_favorite_index(&favorites, 1, 1), Some(3));
        assert_eq!(next_favorite_index(&favorites, 3, 1), Some(1));
        assert_eq!(next_favorite_index(&favorites, 0, -1), Some(3));
        assert_eq!(next_favorite_index(&favorites, 1, -1), Some(3));

        let current_is_favorite = [true, false, true];
        assert_eq!(next_favorite_index(&current_is_favorite, 0, 1), Some(2));
        assert_eq!(next_favorite_index(&current_is_favorite, 2, 1), Some(0));

        assert_eq!(next_favorite_index(&[false, false], 0, 1), None);
        assert_eq!(next_favorite_index(&[], 0, 1), None);
        assert_eq!(next_favorite_index(&[true], 0, 1), Some(0));
    }

    #[test]
    fn scroll_pans_only_when_zoomed_and_follows_scroll_direction() {
        let viewport = egui::vec2(800.0, 600.0);
        let fitted = egui::vec2(800.0, 400.0);

        assert_eq!(
            scroll_preview_pan(
                1.0,
                egui::Vec2::ZERO,
                egui::vec2(30.0, -20.0),
                viewport,
                fitted
            ),
            None
        );
        assert_eq!(
            scroll_preview_pan(2.0, egui::Vec2::ZERO, egui::Vec2::ZERO, viewport, fitted),
            None
        );
        assert_eq!(
            scroll_preview_pan(
                2.0,
                egui::Vec2::ZERO,
                egui::vec2(30.0, -20.0),
                viewport,
                fitted
            ),
            Some(egui::vec2(30.0, -20.0))
        );
        assert_eq!(
            scroll_preview_pan(
                2.0,
                egui::Vec2::ZERO,
                egui::vec2(5000.0, -5000.0),
                viewport,
                fitted
            ),
            Some(egui::vec2(400.0, -100.0))
        );
    }

    #[test]
    fn space_key_requests_zoom_reset() {
        let ctx = egui::Context::default();
        let mut pressed = false;
        let mut output = ctx.run_pass(arrow_input(egui::Key::Space), |ctx| {
            pressed = space_reset_pressed(ctx);
        });
        output.textures_delta.clear();
        assert!(pressed);

        let mut pressed = true;
        let mut output = ctx.run_pass(egui::RawInput::default(), |ctx| {
            pressed = space_reset_pressed(ctx);
        });
        output.textures_delta.clear();
        assert!(!pressed);
    }

    #[test]
    fn s_key_requests_favorite_toggle() {
        let ctx = egui::Context::default();
        let mut pressed = false;
        let mut output = ctx.run_pass(arrow_input(egui::Key::S), |ctx| {
            pressed = favorite_toggle_pressed(ctx);
        });
        output.textures_delta.clear();
        assert!(pressed);

        let mut pressed = true;
        let mut output = ctx.run_pass(egui::RawInput::default(), |ctx| {
            pressed = favorite_toggle_pressed(ctx);
        });
        output.textures_delta.clear();
        assert!(!pressed);
    }

    #[test]
    fn auto_prefetch_plan_loads_stride_8_then_4_then_last() {
        let mut states = vec![ThumbProgress::Pending; 20];
        states[..8].fill(ThumbProgress::Done);

        // Phase 1: one in every 8 (0 is already loaded).
        assert_eq!(auto_prefetch_plan(20, |i| states[i]), vec![8, 16]);
        states[8] = ThumbProgress::Loading;
        states[16] = ThumbProgress::Loading;
        assert!(auto_prefetch_plan(20, |i| states[i]).is_empty());
        states[8] = ThumbProgress::Done;
        states[16] = ThumbProgress::Done;

        // Phase 2: the midpoints, one in every 4.
        assert_eq!(auto_prefetch_plan(20, |i| states[i]), vec![12]);
        states[12] = ThumbProgress::Loading;
        assert!(auto_prefetch_plan(20, |i| states[i]).is_empty());
        states[12] = ThumbProgress::Done;

        // Tail: the last photo is not aligned to the pattern.
        assert_eq!(auto_prefetch_plan(20, |i| states[i]), vec![19]);
        states[19] = ThumbProgress::Loading;
        assert!(auto_prefetch_plan(20, |i| states[i]).is_empty());
        states[19] = ThumbProgress::Done;

        // Everything is loaded: wait for scroll.
        assert!(auto_prefetch_plan(20, |i| states[i]).is_empty());
    }

    fn photo_time(day: u8, hour: u8, minute: u8) -> Option<PhotoTime> {
        PhotoTime::new(2026, 11, day, hour, minute, 0)
    }

    #[test]
    fn timeline_recomputes_bursts_for_favorites_only_and_maps_display_positions() {
        let times = [
            photo_time(6, 9, 0),
            photo_time(6, 9, 1),
            photo_time(6, 9, 2),
            photo_time(6, 9, 5),
        ];
        let favorites = [true, false, false, true];
        let folders = [
            Some("day1".to_string()),
            Some("day1".to_string()),
            Some("other".to_string()),
            Some("day1".to_string()),
        ];
        let snapshot = build_timeline_snapshot(4, 0, &favorites, true, false, &times, &folders);
        assert_eq!(snapshot.markers.len(), 1);
        let marker = &snapshot.markers[0];
        assert_eq!(marker.original_index, 0);
        assert_eq!(marker.display_pos, 0);
        assert_eq!(marker.count, 2);
        // Recomputing with only visible favorites skips the hidden subfolder
        // change, so both favorites stay in one burst.
        assert_eq!(snapshot.eligible_originals.as_slice(), &[0, 3]);
    }

    #[test]
    fn timeline_with_favorite_filter_keeps_markers_at_original_positions() {
        let times = [
            photo_time(6, 9, 0),
            photo_time(6, 9, 1),
            photo_time(6, 15, 0),
        ];
        let favorites = [true, false, true];
        let folders = [None, None, None];
        let snapshot = build_timeline_snapshot(3, 0, &favorites, false, true, &times, &folders);
        assert_eq!(snapshot.markers.len(), 2);
        assert_eq!(snapshot.markers[0].display_pos, 0);
        assert_eq!(snapshot.markers[1].display_pos, 2);
        assert_eq!(snapshot.markers[1].original_index, 2);
    }

    #[test]
    fn timeline_marks_day_and_folder_changes() {
        let times = [
            photo_time(6, 9, 0),
            photo_time(7, 9, 0),
            photo_time(7, 9, 1),
        ];
        let folders = [
            Some("day1".to_string()),
            Some("day1".to_string()),
            Some("day2".to_string()),
        ];
        let favorites = [false; 3];
        let snapshot = build_timeline_snapshot(3, 0, &favorites, false, false, &times, &folders);
        assert!(snapshot.markers[0].day_start);
        assert!(snapshot.markers[0].folder_start);
        assert!(snapshot.markers[1].day_start);
        assert!(!snapshot.markers[1].folder_start);
        assert!(!snapshot.markers[2].day_start);
        assert!(snapshot.markers[2].folder_start);
    }
}

/// True when space is pressed and no text field has focus.
fn space_reset_pressed(ctx: &egui::Context) -> bool {
    if ctx.text_edit_focused() {
        return false;
    }
    ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Space))
}

/// True when `S` is pressed and no text field has focus.
fn favorite_toggle_pressed(ctx: &egui::Context) -> bool {
    if ctx.text_edit_focused() {
        return false;
    }
    ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::S))
}

/// Converts left/right arrow key presses (including key repeat) into a preview
/// step and whether it should only visit favorites. Platform command/control
/// plus arrows jumps between favorites. Keys are left alone while a text field
/// is focused.
fn arrow_navigation_delta(ctx: &egui::Context) -> (isize, bool) {
    if ctx.text_edit_focused() {
        return (0, false);
    }
    ctx.input_mut(|input| {
        let favorite_backward =
            input.count_and_consume_key(egui::Modifiers::COMMAND, egui::Key::ArrowLeft);
        let favorite_forward =
            input.count_and_consume_key(egui::Modifiers::COMMAND, egui::Key::ArrowRight);
        if favorite_forward != 0 || favorite_backward != 0 {
            return (favorite_forward as isize - favorite_backward as isize, true);
        }
        let backward = input.count_and_consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft);
        let forward = input.count_and_consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight);
        (forward as isize - backward as isize, false)
    })
}

/// Indices shown in the thumbnail strip. While `favorites_only` is active the
/// current photo stays visible even when it is not marked as favorite.
fn visible_thumbnail_indices(
    len: usize,
    favorites: &[bool],
    current: usize,
    favorites_only: bool,
) -> Vec<usize> {
    (0..len)
        .filter(|&index| {
            !favorites_only || index == current || favorites.get(index).copied().unwrap_or(false)
        })
        .collect()
}

/// Counter shown in the header while the strip only lists favorites: the
/// current photo's rank among favorites and the total number of favorites.
fn favorite_counter(index: usize, favorites: &[bool]) -> String {
    let total = favorites.iter().filter(|&&marked| marked).count();
    if favorites.get(index).copied().unwrap_or(false) {
        let rank = favorites
            .iter()
            .take(index + 1)
            .filter(|&&marked| marked)
            .count();
        format!("{rank} / {total}")
    } else {
        format!("0 / {total}")
    }
}

/// Index of the next favorite strictly in the direction of `delta`, wrapping
/// around the list. Returns `None` when no photo is marked as favorite.
fn next_favorite_index(favorites: &[bool], current: usize, delta: isize) -> Option<usize> {
    let len = favorites.len();
    if len == 0 || delta == 0 || !favorites.iter().any(|&marked| marked) {
        return None;
    }
    let step = if delta > 0 { 1isize } else { -1 };
    let current = current.min(len - 1) as isize;
    for offset in 1..=len as isize {
        let candidate = (current + step * offset).rem_euclid(len as isize) as usize;
        if favorites[candidate] {
            return Some(candidate);
        }
    }
    None
}
