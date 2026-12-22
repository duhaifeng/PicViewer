use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use eframe::egui::{
    self, Align, Align2, Color32, ColorImage, Context, CursorIcon, FontId, Key, Margin, Painter,
    Pos2, Rect, RichText, Sense, Shadow, Shape, Stroke, StrokeKind, TextureHandle, TextureOptions,
    Vec2, ViewportCommand, pos2, vec2,
};

use crate::decode::{THUMBNAIL_MAX_SIDE, load_thumbnail_cached};
use crate::formats::dialog_extensions;
use crate::gallery::{index_of, scan_siblings};
use crate::loader::ImageLoader;
use crate::theme;
use crate::thumb_cache::{self, SourceStamp};

/// Matches the native macOS titlebar so content lines up with the traffic-light buttons.
const TOP_BAR_HEIGHT: f32 = 30.0;
const THUMB_SLOT: f32 = 70.0;
const THUMB_GAP: f32 = 10.0;
const FILMSTRIP_HEIGHT: f32 = THUMB_SLOT + 26.0;
const NAV_RADIUS: f32 = 22.0;
const STAGE_MARGIN: Vec2 = vec2(84.0, 28.0);
/// 内存里最多保留多少张已解码的大图（当前图加上它前后相邻的图片）。
const MAX_LOADED_IMAGES: usize = 5;
/// 每帧最多上传多少张缩略图纹理，避免一次性涌入太多造成卡顿。
const THUMBS_PER_FRAME: usize = 48;

struct ThumbMessage {
    generation: u64,
    path: PathBuf,
    image: Result<ColorImage, String>,
}

#[derive(Clone)]
struct ImageInfo {
    width: usize,
    height: usize,
    bytes: Option<u64>,
    has_alpha: bool,
}

struct LoadedEntry {
    stamp: Option<SourceStamp>,
    result: Result<(TextureHandle, ImageInfo), String>,
}

pub struct PicViewerApp {
    files: Vec<PathBuf>,
    current_index: usize,
    current_texture: Option<TextureHandle>,
    current_info: Option<ImageInfo>,
    current_error: Option<String>,
    loaded: HashMap<PathBuf, LoadedEntry>,
    loader: ImageLoader,
    thumbs: HashMap<PathBuf, TextureHandle>,
    thumb_failed: HashSet<PathBuf>,
    generation: Arc<AtomicU64>,
    thumb_rx: Option<Receiver<ThumbMessage>>,
    scroll_to_current: bool,
    last_title: String,
}

impl PicViewerApp {
    pub fn new(cc: &eframe::CreationContext<'_>, initial_path: Option<PathBuf>) -> Self {
        install_cjk_fonts(&cc.egui_ctx);
        theme::apply(&cc.egui_ctx);

        // 启动时顺手清理一次过大的缩略图缓存，不阻塞界面。
        thread::spawn(thumb_cache::prune);

        let mut app = Self {
            files: Vec::new(),
            current_index: 0,
            current_texture: None,
            current_info: None,
            current_error: None,
            loaded: HashMap::new(),
            loader: ImageLoader::new(&cc.egui_ctx, 2),
            thumbs: HashMap::new(),
            thumb_failed: HashSet::new(),
            generation: Arc::new(AtomicU64::new(0)),
            thumb_rx: None,
            scroll_to_current: false,
            last_title: String::new(),
        };

        if let Some(path) = initial_path {
            app.open_path(&cc.egui_ctx, path);
        }

        #[cfg(target_os = "macos")]
        {
            crate::macos_open::attach_context(&cc.egui_ctx);
            app.open_pending_macos_files(&cc.egui_ctx);
        }

        app
    }

    fn open_pending_macos_files(&mut self, ctx: &Context) {
        #[cfg(target_os = "macos")]
        {
            if let Some(path) = crate::macos_open::take_pending().into_iter().next() {
                self.open_path(ctx, path);
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = ctx;
        }
    }

    fn open_path(&mut self, ctx: &Context, path: PathBuf) {
        let path = absolutize(path);
        if !path.is_file() {
            self.current_texture = None;
            self.current_info = None;
            self.current_error = Some(crate::tr!("找不到文件：{path}", path = path.display()));
            return;
        }

        self.files = scan_siblings(&path);
        self.current_index = index_of(&self.files, &path).unwrap_or(0);
        self.thumbs.clear();
        self.thumb_failed.clear();
        self.loaded.clear();
        self.loader.reset();
        self.current_texture = None;
        self.current_info = None;
        self.current_error = None;
        self.scroll_to_current = true;
        self.load_current(ctx);
        self.start_thumbnail_workers(ctx);
    }

    fn current_path(&self) -> Option<&PathBuf> {
        self.files.get(self.current_index)
    }

    fn load_current(&mut self, ctx: &Context) {
        let Some(path) = self.current_path().cloned() else {
            self.current_texture = None;
            self.current_info = None;
            self.current_error = None;
            return;
        };

        self.apply_loaded(&path);
        self.request_loads();
        self.scroll_to_current = true;
        self.update_window_title(ctx);
    }

    /// 如果 `path` 已经解码好，就把它设为当前显示的图片。返回是否已就绪。
    ///
    /// 还没解码好时保留上一张图片的画面，等后台加载完成后再替换，避免切换时界面卡住或闪烁。
    fn apply_loaded(&mut self, path: &Path) -> bool {
        // 图片在磁盘上被修改过，缓存的内容已经过期。
        let stale = self
            .loaded
            .get(path)
            .is_some_and(|entry| entry.stamp != SourceStamp::of(path));
        if stale {
            self.loaded.remove(path);
        }

        match self.loaded.get(path).map(|entry| &entry.result) {
            Some(Ok((texture, info))) => {
                self.current_texture = Some(texture.clone());
                self.current_info = Some(info.clone());
                self.current_error = None;
                true
            }
            Some(Err(error)) => {
                self.current_texture = None;
                self.current_info = None;
                self.current_error = Some(error.clone());
                true
            }
            None => {
                self.current_info = None;
                self.current_error = None;
                false
            }
        }
    }

    /// 请求加载当前图片，并预加载前后相邻的两张，这样逐张翻看时几乎是瞬间切换。
    fn request_loads(&mut self) {
        let count = self.files.len();
        if count == 0 {
            return;
        }
        let mut indices = vec![
            self.current_index,
            (self.current_index + 1) % count,
            (self.current_index + count - 1) % count,
        ];
        indices.dedup();
        let mut wanted: Vec<PathBuf> = Vec::new();
        for index in indices {
            let path = &self.files[index];
            if !self.loaded.contains_key(path) && !wanted.contains(path) {
                wanted.push(path.clone());
            }
        }
        self.loader.request(wanted);
    }

    fn poll_loads(&mut self, ctx: &Context) {
        let results = self.loader.poll();
        if results.is_empty() {
            return;
        }

        for result in results {
            let path = result.path;
            let entry = result.image.map(|loaded| {
                let [width, height] = loaded.image.resolution();
                let info = ImageInfo {
                    width,
                    height,
                    bytes: std::fs::metadata(&path).ok().map(|meta| meta.len()),
                    has_alpha: loaded.has_alpha,
                };
                let texture = ctx.load_texture(
                    format!("main:{}", path.display()),
                    loaded.image,
                    TextureOptions::LINEAR,
                );
                (texture, info)
            });
            self.loaded.insert(
                path.clone(),
                LoadedEntry {
                    stamp: result.stamp,
                    result: entry,
                },
            );
            if self.current_path() == Some(&path) {
                self.apply_loaded(&path);
            }
        }

        self.evict_loaded();
        ctx.request_repaint();
    }

    /// 只保留离当前图片最近的几张，避免翻看大文件夹时内存不断增长。
    fn evict_loaded(&mut self) {
        let count = self.files.len();
        while self.loaded.len() > MAX_LOADED_IMAGES && count > 0 {
            let distance = |path: &PathBuf| {
                let index = self.files.iter().position(|file| file == path);
                index.map_or(usize::MAX, |index| {
                    let forward = (index + count - self.current_index) % count;
                    forward.min(count - forward)
                })
            };
            let Some(farthest) = self.loaded.keys().max_by_key(|path| distance(path)).cloned()
            else {
                break;
            };
            self.loaded.remove(&farthest);
        }
    }

    fn start_thumbnail_workers(&mut self, ctx: &Context) {
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let (tx, rx) = mpsc::channel();
        self.thumb_rx = Some(rx);

        // 从当前图片开始向两侧交替处理，让用户眼前的缩略图最先出现。
        let count = self.files.len();
        let mut order = Vec::with_capacity(count);
        for step in 0..count {
            let offset = step.div_ceil(2);
            let index = if step % 2 == 1 {
                self.current_index + offset
            } else {
                self.current_index.wrapping_sub(offset)
            };
            if index < count {
                order.push(index);
            }
        }
        let mut seen = vec![false; count];
        order.retain(|&index| !std::mem::replace(&mut seen[index], true));
        for (index, seen) in seen.iter().enumerate() {
            if !seen {
                order.push(index);
            }
        }

        let jobs: Arc<Vec<PathBuf>> =
            Arc::new(order.into_iter().map(|index| self.files[index].clone()).collect());
        let cursor = Arc::new(AtomicUsize::new(0));
        let threads = thread::available_parallelism()
            .map_or(2, |n| n.get())
            .saturating_sub(1)
            .clamp(1, 4);
        for _ in 0..threads {
            let jobs = Arc::clone(&jobs);
            let cursor = Arc::clone(&cursor);
            let generation_flag = Arc::clone(&self.generation);
            let tx = tx.clone();
            let ctx = ctx.clone();
            thread::spawn(move || {
                decode_thumbnails(generation, generation_flag, jobs, cursor, tx, ctx);
            });
        }
    }

    fn poll_thumbnails(&mut self, ctx: &Context) {
        let Some(rx) = self.thumb_rx.as_ref() else {
            return;
        };

        let current_generation = self.generation.load(Ordering::SeqCst);
        let mut uploaded = 0;
        while uploaded < THUMBS_PER_FRAME {
            let Ok(message) = rx.try_recv() else {
                return ctx_repaint_if(ctx, uploaded > 0);
            };
            if message.generation != current_generation {
                continue;
            }
            uploaded += 1;
            match message.image {
                Ok(image) => {
                    let key = message.path.display().to_string();
                    let texture =
                        ctx.load_texture(format!("thumb:{key}"), image, TextureOptions::LINEAR);
                    self.thumbs.insert(message.path, texture);
                }
                Err(_) => {
                    self.thumb_failed.insert(message.path);
                }
            }
        }
        // 这一帧上传的数量到上限了，下一帧继续。
        ctx.request_repaint();
    }

    fn show_index(&mut self, ctx: &Context, index: usize) {
        if self.files.is_empty() {
            return;
        }
        let index = index % self.files.len();
        if index == self.current_index && self.current_texture.is_some() {
            self.scroll_to_current = true;
            return;
        }
        self.current_index = index;
        self.load_current(ctx);
    }

    fn show_previous(&mut self, ctx: &Context) {
        if self.files.is_empty() {
            return;
        }
        let index = if self.current_index == 0 {
            self.files.len() - 1
        } else {
            self.current_index - 1
        };
        self.show_index(ctx, index);
    }

    fn show_next(&mut self, ctx: &Context) {
        if self.files.is_empty() {
            return;
        }
        let index = (self.current_index + 1) % self.files.len();
        self.show_index(ctx, index);
    }

    fn pick_file(&mut self, ctx: &Context) {
        let mut dialog = rfd::FileDialog::new()
            .set_title(crate::tr!("打开图片"))
            .add_filter(crate::tr!("图片"), &dialog_extensions());
        if let Some(path) = self.current_path()
            && let Some(parent) = path.parent()
        {
            dialog = dialog.set_directory(parent);
        }
        if let Some(path) = dialog.pick_file() {
            self.open_path(ctx, path);
        }
    }

    fn handle_keyboard(&mut self, ctx: &Context) {
        let mut go_prev = false;
        let mut go_next = false;
        let mut open = false;
        let mut quit = false;

        ctx.input_mut(|input| {
            if input.consume_key(egui::Modifiers::COMMAND, Key::O) {
                open = true;
            }
            if input.consume_key(egui::Modifiers::NONE, Key::ArrowLeft)
                || input.consume_key(egui::Modifiers::NONE, Key::ArrowUp)
            {
                go_prev = true;
            }
            if input.consume_key(egui::Modifiers::NONE, Key::ArrowRight)
                || input.consume_key(egui::Modifiers::NONE, Key::ArrowDown)
                || input.consume_key(egui::Modifiers::NONE, Key::Space)
            {
                go_next = true;
            }
            if input.consume_key(egui::Modifiers::NONE, Key::Escape) {
                quit = true;
            }
        });

        if open {
            self.pick_file(ctx);
        }
        if go_prev {
            self.show_previous(ctx);
        }
        if go_next {
            self.show_next(ctx);
        }
        if quit {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }

    fn update_window_title(&mut self, ctx: &Context) {
        let title = match self.current_path() {
            Some(path) => format!("{} - PicViewer", file_name(path)),
            None => "PicViewer".to_owned(),
        };
        if title != self.last_title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.last_title = title;
        }
    }

    fn draw_top_bar(&mut self, ui: &mut egui::Ui) {
        let rect = ui.max_rect();

        let drag = ui.interact(
            rect,
            ui.scope_id().with("titlebar"),
            Sense::click_and_drag(),
        );
        if drag.drag_started() {
            ui.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        if drag.double_clicked() {
            let maximized = ui.input(|input| input.viewport().maximized.unwrap_or(false));
            ui.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
        }

        let painter = ui.painter();
        painter.hline(
            rect.x_range(),
            rect.bottom() - 0.5,
            Stroke::new(1.0, theme::BORDER),
        );

        let center_y = rect.center().y;
        let name_galley = painter.layout_no_wrap(
            match self.current_path() {
                Some(path) => truncate_middle(&file_name(path), 48),
                None => "PicViewer".to_owned(),
            },
            FontId::proportional(13.0),
            if self.files.is_empty() {
                theme::TEXT_DIM
            } else {
                theme::TEXT
            },
        );
        let meta = self.current_meta_line();
        let meta_galley = (!meta.is_empty())
            .then(|| painter.layout_no_wrap(meta, FontId::proportional(11.5), theme::TEXT_FAINT));
        let gap = 10.0;
        let total_width = name_galley.size().x
            + meta_galley
                .as_ref()
                .map_or(0.0, |galley| gap + galley.size().x);
        let content_left = rect.left() + theme::TITLEBAR_INSET;
        let mut x = ((content_left + rect.right()) / 2.0 - total_width / 2.0).max(content_left + 8.0);
        let name_width = name_galley.size().x;
        let name_height = name_galley.size().y;
        painter.galley(
            pos2(x, center_y - name_height / 2.0),
            name_galley,
            theme::TEXT,
        );
        x += name_width + gap;
        if let Some(galley) = meta_galley {
            let height = galley.size().y;
            painter.galley(pos2(x, center_y - height / 2.0), galley, theme::TEXT_FAINT);
        }

        if !self.files.is_empty() {
            let counter = painter.layout_no_wrap(
                format!("{} / {}", self.current_index + 1, self.files.len()),
                FontId::proportional(11.5),
                theme::TEXT_DIM,
            );
            let pill = Rect::from_min_max(
                pos2(
                    rect.right() - 14.0 - counter.size().x - 20.0,
                    center_y - 10.0,
                ),
                pos2(rect.right() - 14.0, center_y + 10.0),
            );
            painter.rect_filled(pill, 10, theme::BG_CONTROL);
            painter.galley(
                pill.center() - counter.size() / 2.0,
                counter,
                theme::TEXT_DIM,
            );
        }
    }

    fn current_meta_line(&self) -> String {
        let Some(info) = &self.current_info else {
            return String::new();
        };
        let mut parts = vec![format!("{} × {}", info.width, info.height)];
        if let Some(bytes) = info.bytes {
            parts.push(format_bytes(bytes));
        }
        if let Some(ext) = self
            .current_path()
            .and_then(|path| path.extension())
            .map(|ext| ext.to_string_lossy().to_uppercase())
        {
            parts.push(ext);
        }
        parts.join("  ·  ")
    }

    fn draw_stage(&mut self, ui: &mut egui::Ui) {
        let rect = ui.max_rect();

        if let Some(texture) = &self.current_texture {
            let area = rect.shrink2(STAGE_MARGIN);
            let fitted = fit_size(texture.resolution_vec2(), area.size(), 1.0);
            let image_rect = Align2::CENTER_CENTER.align_size_within_rect(fitted, area);

            let painter = ui.painter();
            painter.add(
                Shadow {
                    offset: [0, 10],
                    blur: 36,
                    spread: 0,
                    color: Color32::from_black_alpha(150),
                }
                .as_shape(image_rect, 4),
            );
            if self
                .current_info
                .as_ref()
                .is_some_and(|info| info.has_alpha)
            {
                paint_checkerboard(painter, image_rect);
            }
            painter.image(
                texture.id(),
                image_rect,
                Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        } else if let Some(error) = self.current_error.clone() {
            self.draw_error_card(ui, rect, &error);
        } else if self.files.is_empty() {
            self.draw_empty_card(ui, rect);
        }
        // 否则图片还在后台加载，舞台先留空。

        if self.files.len() > 1 {
            let hovered = ui.rect_contains_pointer(rect);
            let visible =
                ui.animate_bool_with_time(ui.scope_id().with("nav_visible"), hovered, 0.18);
            if nav_button(ui, rect, true, visible) {
                self.show_previous(ui.ctx());
            }
            if nav_button(ui, rect, false, visible) {
                self.show_next(ui.ctx());
            }
        }
    }

    fn draw_empty_card(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let card = Rect::from_center_size(rect.center(), vec2(440.0, 290.0));
        paint_card(ui.painter(), card);

        let painter = ui.painter();
        let icon_center = pos2(card.center().x, card.top() + 78.0);
        painter.rect_filled(
            Rect::from_center_size(icon_center, Vec2::splat(76.0)),
            20,
            theme::ACCENT.gamma_multiply(0.12),
        );
        paint_picture_icon(painter, icon_center, 40.0, theme::ACCENT);

        paint_centered_text(
            painter,
            pos2(card.center().x, card.top() + 146.0),
            crate::tr!("打开一张图片开始浏览"),
            FontId::proportional(18.0),
            theme::TEXT,
            card.width() - 40.0,
        );
        paint_centered_text(
            painter,
            pos2(card.center().x, card.top() + 176.0),
            crate::tr!("同一文件夹中的其他图片会排列在底部"),
            FontId::proportional(13.0),
            theme::TEXT_DIM,
            card.width() - 40.0,
        );

        let button_rect =
            Rect::from_center_size(pos2(card.center().x, card.top() + 222.0), vec2(160.0, 38.0));
        if primary_button(ui, button_rect, crate::tr!("选择图片")).clicked() {
            self.pick_file(ui.ctx());
        }

        let hint = crate::tr!(
            "← →  切换图片      {open}  打开      Esc  退出",
            open = open_shortcut_label()
        );
        paint_centered_text(
            ui.painter(),
            pos2(card.center().x, card.bottom() - 22.0),
            &hint,
            FontId::proportional(11.5),
            theme::TEXT_FAINT,
            card.width() - 32.0,
        );
    }

    fn draw_error_card(&mut self, ui: &mut egui::Ui, rect: Rect, error: &str) {
        let card = Rect::from_center_size(rect.center(), vec2(420.0, 200.0));
        paint_card(ui.painter(), card);

        let painter = ui.painter();
        let icon_center = pos2(card.center().x, card.top() + 54.0);
        painter.circle_filled(icon_center, 24.0, theme::DANGER.gamma_multiply(0.15));
        painter.text(
            icon_center,
            Align2::CENTER_CENTER,
            "!",
            FontId::proportional(22.0),
            theme::DANGER,
        );
        paint_centered_text(
            painter,
            pos2(card.center().x, card.top() + 104.0),
            crate::tr!("无法显示这张图片"),
            FontId::proportional(16.0),
            theme::TEXT,
            card.width() - 40.0,
        );
        painter.text(
            pos2(card.center().x, card.top() + 132.0),
            Align2::CENTER_CENTER,
            truncate_middle(error, 60),
            FontId::proportional(12.0),
            theme::TEXT_DIM,
        );

        if self.files.is_empty() {
            let button_rect = Rect::from_center_size(
                pos2(card.center().x, card.bottom() - 34.0),
                vec2(148.0, 34.0),
            );
            if primary_button(ui, button_rect, crate::tr!("重新选择")).clicked() {
                self.pick_file(ui.ctx());
            }
        }
    }

    fn draw_filmstrip(&mut self, ui: &mut egui::Ui) {
        let rect = ui.max_rect();
        ui.painter().hline(
            rect.x_range(),
            rect.top() - 12.5,
            Stroke::new(1.0, theme::BORDER),
        );

        let mut clicked = None;
        egui::ScrollArea::horizontal()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = THUMB_GAP;
                    let count = self.files.len() as f32;
                    let total = count * THUMB_SLOT + (count - 1.0).max(0.0) * THUMB_GAP;
                    let leading = ((ui.available_width() - total) / 2.0).max(12.0);
                    ui.add_space(leading - THUMB_GAP);

                    for (index, path) in self.files.iter().enumerate() {
                        let selected = index == self.current_index;
                        let response = draw_thumb(
                            ui,
                            path,
                            self.thumbs.get(path),
                            self.thumb_failed.contains(path),
                            selected,
                        );
                        if selected && self.scroll_to_current {
                            response.scroll_to_me(Some(Align::Center));
                        }
                        if response.clicked() {
                            clicked = Some(index);
                        }
                    }
                    ui.add_space(12.0);
                });
            });
        self.scroll_to_current = false;

        if let Some(index) = clicked {
            self.show_index(ui.ctx(), index);
        }
    }
}

impl eframe::App for PicViewerApp {
    fn logic(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.poll_loads(ctx);
        self.poll_thumbnails(ctx);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        theme::BG_STAGE.to_normalized_gamma_f32()
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.open_pending_macos_files(ui.ctx());
        self.handle_keyboard(ui.ctx());
        self.poll_loads(ui.ctx());
        self.poll_thumbnails(ui.ctx());

        egui::Panel::top("top_bar")
            .exact_size(TOP_BAR_HEIGHT)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(theme::BG_BAR))
            .show(ui, |ui| self.draw_top_bar(ui));

        if !self.files.is_empty() {
            egui::Panel::bottom("filmstrip")
                .exact_size(FILMSTRIP_HEIGHT)
                .show_separator_line(false)
                .frame(
                    egui::Frame::new()
                        .fill(theme::BG_BAR)
                        .inner_margin(Margin::symmetric(0, 13)),
                )
                .show(ui, |ui| self.draw_filmstrip(ui));
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::BG_STAGE))
            .show(ui, |ui| self.draw_stage(ui));
    }
}

fn decode_thumbnails(
    generation: u64,
    current: Arc<AtomicU64>,
    jobs: Arc<Vec<PathBuf>>,
    cursor: Arc<AtomicUsize>,
    tx: Sender<ThumbMessage>,
    ctx: Context,
) {
    loop {
        if current.load(Ordering::SeqCst) != generation {
            break;
        }
        let Some(path) = jobs.get(cursor.fetch_add(1, Ordering::SeqCst)).cloned() else {
            break;
        };
        let image = std::panic::catch_unwind(|| load_thumbnail_cached(&path, THUMBNAIL_MAX_SIDE))
            .unwrap_or_else(|_| Err(String::from("decoder panicked")));
        if tx
            .send(ThumbMessage {
                generation,
                path,
                image,
            })
            .is_err()
        {
            break;
        }
        ctx.request_repaint();
    }
}

fn ctx_repaint_if(ctx: &Context, condition: bool) {
    if condition {
        ctx.request_repaint();
    }
}

fn draw_thumb(
    ui: &mut egui::Ui,
    path: &Path,
    texture: Option<&TextureHandle>,
    failed: bool,
    selected: bool,
) -> egui::Response {
    let (slot, response) = ui.allocate_exact_size(Vec2::splat(THUMB_SLOT), Sense::click());
    // 胶片条可能有成百上千张，只绘制可见范围内的。
    if !ui.is_rect_visible(slot) {
        return response;
    }
    let hover = ui.animate_bool_with_time(response.id, response.hovered(), 0.12);
    let inner = slot.shrink(4.0);
    let painter = ui.painter();

    painter.rect_filled(inner, 8, theme::BG_CONTROL);
    if let Some(texture) = texture {
        let tint = if selected {
            Color32::WHITE
        } else {
            Color32::from_gray((150.0 + 90.0 * hover) as u8)
        };
        egui::Image::from_texture(texture)
            .uv(center_crop_uv(texture.resolution_vec2()))
            .corner_radius(8)
            .tint(tint)
            .paint_at(ui, inner);
    } else {
        let (label, color) = if failed {
            ("!", theme::DANGER)
        } else {
            ("···", theme::TEXT_FAINT)
        };
        painter.text(
            inner.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(14.0),
            color,
        );
    }

    if selected {
        ui.painter().rect_stroke(
            slot,
            11,
            Stroke::new(2.0, theme::ACCENT),
            StrokeKind::Inside,
        );
    } else if hover > 0.0 {
        ui.painter().rect_stroke(
            slot,
            11,
            Stroke::new(1.0, Color32::from_white_alpha((40.0 * hover) as u8)),
            StrokeKind::Inside,
        );
    }

    response
        .on_hover_text(file_name(path))
        .on_hover_cursor(CursorIcon::PointingHand)
}

fn nav_button(ui: &mut egui::Ui, stage: Rect, left: bool, visible: f32) -> bool {
    let x = if left {
        stage.left() + 40.0
    } else {
        stage.right() - 40.0
    };
    let center = pos2(x, stage.center().y);
    let id = ui.scope_id().with(("nav", left));
    let response = ui.interact(
        Rect::from_center_size(center, Vec2::splat(NAV_RADIUS * 2.0)),
        id,
        Sense::click(),
    );
    let hover = ui.animate_bool_with_time(id.with("hover"), response.hovered(), 0.12);
    let alpha = visible.max(hover);

    if alpha > 0.0 {
        let painter = ui.painter();
        let fill = Color32::from_black_alpha((120.0 + 70.0 * hover) as u8).gamma_multiply(alpha);
        painter.circle_filled(center, NAV_RADIUS, fill);
        painter.circle_stroke(
            center,
            NAV_RADIUS,
            Stroke::new(
                1.0,
                Color32::from_white_alpha((28.0 + 30.0 * hover) as u8).gamma_multiply(alpha),
            ),
        );
        let dir = if left { -1.0 } else { 1.0 };
        let chevron = vec![
            center + vec2(-4.0 * dir, -8.0),
            center + vec2(4.0 * dir, 0.0),
            center + vec2(-4.0 * dir, 8.0),
        ];
        painter.add(Shape::line(
            chevron,
            Stroke::new(2.2, Color32::WHITE.gamma_multiply(alpha)),
        ));
    }

    response
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(if left {
            crate::tr!("上一张  ←")
        } else {
            crate::tr!("下一张  →")
        })
        .clicked()
}

fn primary_button(ui: &mut egui::Ui, rect: Rect, label: &str) -> egui::Response {
    let fill = if ui.rect_contains_pointer(rect) {
        theme::ACCENT_HOVER
    } else {
        theme::ACCENT
    };
    ui.put(
        rect,
        egui::Button::new(RichText::new(label).size(14.0).color(Color32::WHITE))
            .fill(fill)
            .corner_radius(10),
    )
    .on_hover_cursor(CursorIcon::PointingHand)
}

fn open_shortcut_label() -> &'static str {
    if cfg!(target_os = "macos") {
        "⌘O"
    } else {
        "Ctrl+O"
    }
}

fn paint_centered_text(
    painter: &Painter,
    center: Pos2,
    text: &str,
    font: FontId,
    color: Color32,
    max_width: f32,
) {
    let galley = painter.layout(text.to_owned(), font, color, max_width);
    painter.galley(center - galley.size() / 2.0, galley, color);
}

fn paint_card(painter: &Painter, card: Rect) {
    painter.add(
        Shadow {
            offset: [0, 12],
            blur: 40,
            spread: 0,
            color: Color32::from_black_alpha(120),
        }
        .as_shape(card, 18),
    );
    painter.rect_filled(card, 18, theme::BG_CARD);
    painter.rect_stroke(
        card,
        18,
        Stroke::new(1.0, theme::BORDER),
        StrokeKind::Inside,
    );
}

fn paint_picture_icon(painter: &Painter, center: Pos2, size: f32, color: Color32) {
    let frame = Rect::from_center_size(center, vec2(size, size * 0.8));
    let stroke = Stroke::new(2.0, color);
    painter.rect_stroke(frame, 6, stroke, StrokeKind::Middle);
    painter.circle_filled(
        frame.left_top() + vec2(size * 0.28, size * 0.24),
        size * 0.08,
        color,
    );
    let base = frame.bottom() - size * 0.14;
    painter.add(Shape::line(
        vec![
            pos2(frame.left() + size * 0.12, base),
            pos2(frame.left() + size * 0.38, frame.top() + size * 0.38),
            pos2(frame.left() + size * 0.56, base - size * 0.14),
            pos2(frame.left() + size * 0.70, frame.top() + size * 0.46),
            pos2(frame.right() - size * 0.12, base),
        ],
        stroke,
    ));
}

fn paint_checkerboard(painter: &Painter, rect: Rect) {
    let painter = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
    painter.rect_filled(rect, 0, Color32::from_gray(58));
    let tile = 10.0;
    let cols = (rect.width() / tile).ceil() as usize;
    let rows = (rect.height() / tile).ceil() as usize;
    for row in 0..rows {
        for col in (row % 2..cols).step_by(2) {
            let min = rect.min + vec2(col as f32 * tile, row as f32 * tile);
            painter.rect_filled(
                Rect::from_min_size(min, Vec2::splat(tile)),
                0,
                Color32::from_gray(44),
            );
        }
    }
}

fn center_crop_uv(size: Vec2) -> Rect {
    if size.x <= 0.0 || size.y <= 0.0 {
        return Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
    }
    if size.x > size.y {
        let span = size.y / size.x;
        let start = (1.0 - span) / 2.0;
        Rect::from_min_max(pos2(start, 0.0), pos2(start + span, 1.0))
    } else {
        let span = size.x / size.y;
        let start = (1.0 - span) / 2.0;
        Rect::from_min_max(pos2(0.0, start), pos2(1.0, start + span))
    }
}

fn fit_size(image: Vec2, available: Vec2, max_scale: f32) -> Vec2 {
    if image.x <= 0.0 || image.y <= 0.0 || available.x <= 0.0 || available.y <= 0.0 {
        return Vec2::ZERO;
    }
    let scale = (available.x / image.x)
        .min(available.y / image.y)
        .min(max_scale);
    image * scale
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

fn truncate_middle(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_owned();
    }
    let keep = max_chars.saturating_sub(1) / 2;
    let head: String = text.chars().take(keep).collect();
    let tail: String = text.chars().skip(count - keep).collect();
    format!("{head}…{tail}")
}

fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

fn absolutize(path: PathBuf) -> PathBuf {
    if path.is_absolute() {
        path
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(&path))
            .unwrap_or(path)
    }
}

fn install_cjk_fonts(ctx: &Context) {
    let Some((bytes, index)) = load_system_cjk_font() else {
        return;
    };

    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "cjk".to_owned(),
        Arc::new(egui::FontData::from_blob(Arc::new(bytes), index)),
    );
    fonts
        .families
        .entry(egui::FontFamily::Proportional)
        .or_default()
        .push("cjk".to_owned());
    fonts
        .families
        .entry(egui::FontFamily::Monospace)
        .or_default()
        .push("cjk".to_owned());
    ctx.set_fonts(fonts);
}

fn load_system_cjk_font() -> Option<(Vec<u8>, u32)> {
    for (path, index) in cjk_font_candidates() {
        if let Ok(bytes) = std::fs::read(path) {
            return Some((bytes, *index));
        }
    }
    None
}

fn cjk_font_candidates() -> &'static [(&'static str, u32)] {
    #[cfg(target_os = "macos")]
    {
        match crate::i18n::locale() {
            crate::i18n::Locale::Japanese => &[
                ("/System/Library/Fonts/Hiragino Sans GB.ttc", 0),
                ("/Library/Fonts/Arial Unicode.ttf", 0),
                ("/System/Library/Fonts/Supplemental/Arial Unicode.ttf", 0),
            ],
            crate::i18n::Locale::TraditionalChinese => &[
                ("/System/Library/Fonts/Hiragino Sans GB.ttc", 0),
                ("/System/Library/Fonts/Supplemental/Songti.ttc", 0),
                ("/Library/Fonts/Arial Unicode.ttf", 0),
            ],
            _ => &[
                ("/System/Library/Fonts/Hiragino Sans GB.ttc", 0),
                ("/System/Library/Fonts/STHeiti Light.ttc", 0),
                ("/Library/Fonts/Arial Unicode.ttf", 0),
            ],
        }
    }
    #[cfg(target_os = "windows")]
    {
        match crate::i18n::locale() {
            crate::i18n::Locale::Japanese => &[
                ("C:\\Windows\\Fonts\\YuGothM.ttc", 0),
                ("C:\\Windows\\Fonts\\YuGothR.ttc", 0),
                ("C:\\Windows\\Fonts\\meiryo.ttc", 0),
                ("C:\\Windows\\Fonts\\msgothic.ttc", 0),
                ("C:\\Windows\\Fonts\\msyh.ttc", 0),
            ],
            crate::i18n::Locale::TraditionalChinese => &[
                ("C:\\Windows\\Fonts\\msjh.ttc", 0),
                ("C:\\Windows\\Fonts\\msjh.ttf", 0),
                ("C:\\Windows\\Fonts\\mingliu.ttc", 0),
                ("C:\\Windows\\Fonts\\msyh.ttc", 0),
            ],
            _ => &[
                ("C:\\Windows\\Fonts\\msyh.ttc", 0),
                ("C:\\Windows\\Fonts\\msyh.ttf", 0),
                ("C:\\Windows\\Fonts\\simhei.ttf", 0),
                ("C:\\Windows\\Fonts\\simsun.ttc", 0),
            ],
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        &[
            ("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", 0),
            ("/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc", 0),
            ("/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc", 0),
            ("/usr/share/fonts/truetype/wqy/wqy-microhei.ttc", 0),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn center_crop_keeps_square_region() {
        let wide = center_crop_uv(vec2(200.0, 100.0));
        assert!((wide.width() - 0.5).abs() < 1e-6);
        assert!((wide.min.x - 0.25).abs() < 1e-6);

        let tall = center_crop_uv(vec2(100.0, 400.0));
        assert!((tall.height() - 0.25).abs() < 1e-6);
    }

    #[test]
    fn fit_size_never_upscales_past_limit() {
        let fitted = fit_size(vec2(100.0, 50.0), vec2(1000.0, 1000.0), 1.0);
        assert_eq!(fitted, vec2(100.0, 50.0));

        let shrunk = fit_size(vec2(2000.0, 1000.0), vec2(500.0, 500.0), 1.0);
        assert_eq!(shrunk, vec2(500.0, 250.0));
    }

    #[test]
    fn formats_sizes_and_truncates_names() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1536), "1.5 KB");
        assert_eq!(truncate_middle("short.png", 20), "short.png");
        assert_eq!(truncate_middle("abcdefghijkl", 7).chars().count(), 7);
    }
}
