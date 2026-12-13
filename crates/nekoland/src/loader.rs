use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
};

use crate::state::Nekoland;

/// Upper bound above which a *separate* CJK bold TTC file (e.g. 20 MiB
/// `NotoSansCJK-Bold.ttc`) is skipped in favor of sharing `cjk_regular`
/// (spec 13 R-PERF-6).
const MAX_SEPARATE_CJK_BOLD_BYTES: u64 = 8 * 1024 * 1024;

type FontBytes = Arc<dyn AsRef<[u8]> + Send + Sync>;

fn load_test_font_bytes() -> Option<Vec<u8>> {
    if let Some(value) = std::env::var_os("NEKOLAND_TEST_FONT") {
        let candidate = PathBuf::from(&value);
        if candidate.is_file()
            && let Ok(bytes) = std::fs::read(&candidate)
        {
            return Some(bytes);
        }
    }
    let repo_font = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fonts/DejaVuSans.ttf");
    if let Ok(bytes) = std::fs::read(&repo_font) {
        return Some(bytes);
    }
    std::fs::read("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf").ok()
}

/// A decoded image, ready to be imported into the renderer on the main thread.
#[derive(Debug, Clone)]
pub struct DecodedImage {
    pub path: PathBuf,
    /// Cache identity beyond `path`: the fill mode and background color for
    /// wallpaper variants (07 §3.1). `None` for ordinary images.
    pub variant: Option<ImageVariant>,
    pub requested: (u32, u32),
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// 07 §3.1: how a wallpaper fills the output. Part of the image cache key so
/// a reload that changes it re-decodes the wallpaper.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ImageVariant {
    pub mode: nekoland_config::WallpaperMode,
    pub background: [u8; 3],
}

pub enum LoaderEvent {
    Ready {
        ui_fonts: nekoland_ui::FontSet,
        font_selection: nekoland_ui::FontSelection,
    },
    Apps(Vec<nekoland_shell::apps::AppEntry>),
    Fonts {
        ui_fonts: nekoland_ui::FontSet,
        font_selection: nekoland_ui::FontSelection,
    },
    Image(DecodedImage),
    ImageFailed {
        path: PathBuf,
        requested: (u32, u32),
    },
    IconPath {
        name: String,
        theme: String,
        path: Option<PathBuf>,
    },
    Wallpaper(DecodedImage),
    BlurredWallpaper(DecodedImage),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoaderRequest {
    ScanApps {
        icon_theme: String,
    },
    ReloadFonts {
        font: String,
        font_cjk: String,
    },
    LoadImage {
        path: PathBuf,
        width: u32,
        height: u32,
        fit: ImageFit,
    },
    ResolveIconPath {
        name: String,
        theme: String,
    },
    LoadWallpaper {
        path: PathBuf,
        width: u32,
        height: u32,
        mode: nekoland_config::WallpaperMode,
        background: [u8; 3],
    },
    LoadBlurredWallpaper {
        path: PathBuf,
        width: u32,
        height: u32,
        mode: nekoland_config::WallpaperMode,
        background: [u8; 3],
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFit {
    Contain,
    Cover,
}

#[derive(Debug, Clone)]
struct FontConfig {
    font: String,
    font_cjk: String,
    test_font: bool,
}

pub fn start(
    state: &mut Nekoland,
    font: String,
    font_cjk: String,
    icon_theme: String,
) -> anyhow::Result<()> {
    let (result_tx, result_channel) = smithay::reexports::calloop::channel::channel();
    let (request_tx, request_rx) = mpsc::channel::<LoaderRequest>();
    let initial_icon_theme = icon_theme;
    let initial_fonts = FontConfig {
        font,
        font_cjk,
        test_font: std::env::var_os("NEKOLAND_TEST_FONT").is_some(),
    };
    std::thread::Builder::new()
        .name("loader".to_owned())
        .spawn(move || {
            let mut fonts_config = initial_fonts;
            let (ui_fonts, font_selection) = load_fonts(&fonts_config);
            let mut icon_options = svg_icon_options(&ui_fonts);
            if result_tx
                .send(LoaderEvent::Ready {
                    ui_fonts,
                    font_selection,
                })
                .is_err()
            {
                return;
            }
            trim_allocator();
            let apps = crate::apps::scan_prepared(&initial_icon_theme);
            if result_tx.send(LoaderEvent::Apps(apps)).is_err() {
                return;
            }
            for request in request_rx {
                let Some(event) = handle_request(request, &mut fonts_config, &mut icon_options)
                else {
                    continue;
                };
                if result_tx.send(event).is_err() {
                    break;
                }
            }
        })?;
    state.services.loader = Some(request_tx);
    state
        .lh
        .insert_source(result_channel, |event, _, state: &mut Nekoland| {
            let smithay::reexports::calloop::channel::Event::Msg(event) = event else {
                return;
            };
            state.handle_loader_event(event);
        })
        .map_err(|error| anyhow::anyhow!("failed to install loader channel: {error:?}"))?;
    Ok(())
}

fn handle_request(
    request: LoaderRequest,
    fonts: &mut FontConfig,
    icon_options: &mut resvg::usvg::Options<'static>,
) -> Option<LoaderEvent> {
    let event = match request {
        LoaderRequest::ScanApps { icon_theme } => {
            Some(LoaderEvent::Apps(crate::apps::scan_prepared(&icon_theme)))
        }
        LoaderRequest::ReloadFonts { font, font_cjk } => {
            fonts.font = font;
            fonts.font_cjk = font_cjk;
            let (ui_fonts, font_selection) = load_fonts(fonts);
            *icon_options = svg_icon_options(&ui_fonts);
            Some(LoaderEvent::Fonts {
                ui_fonts,
                font_selection,
            })
        }
        LoaderRequest::LoadImage {
            path,
            width,
            height,
            fit,
        } => Some(
            if let Some(image) = decode_image(&path, width, height, fit, icon_options) {
                LoaderEvent::Image(image)
            } else {
                LoaderEvent::ImageFailed {
                    path,
                    requested: (width, height),
                }
            },
        ),
        LoaderRequest::ResolveIconPath { name, theme } => {
            let path = crate::apps::find_icon(&name, &theme);
            Some(LoaderEvent::IconPath { name, theme, path })
        }
        LoaderRequest::LoadWallpaper {
            path,
            width,
            height,
            mode,
            background,
        } => decode_wallpaper(&path, width, height, mode, background, icon_options)
            .map(LoaderEvent::Wallpaper),
        LoaderRequest::LoadBlurredWallpaper {
            path,
            width,
            height,
            mode,
            background,
        } => decode_blurred_wallpaper(&path, width, height, mode, background)
            .map(LoaderEvent::BlurredWallpaper),
    }?;
    trim_allocator_after_large_work(&event);
    Some(event)
}

/// Multi-arena allocators can keep the freed decode/font buffers resident.
/// Trim once after the large loader jobs (spec 13 R-PERF-12).
fn trim_allocator_after_large_work(event: &LoaderEvent) {
    #[cfg(target_env = "gnu")]
    {
        let large = matches!(
            event,
            LoaderEvent::Ready { .. }
                | LoaderEvent::Fonts { .. }
                | LoaderEvent::Wallpaper(_)
                | LoaderEvent::BlurredWallpaper(_)
        );
        if large {
            trim_allocator();
        }
    }
    #[cfg(not(target_env = "gnu"))]
    let _ = event;
}

fn trim_allocator() {
    #[cfg(target_env = "gnu")]
    {
        // SAFETY: `malloc_trim` is thread-safe and only advises glibc to
        // release free heap pages back to the OS.
        unsafe {
            libc::malloc_trim(0);
        }
    }
}

pub fn reload_fonts(state: &Nekoland, font: String, font_cjk: String) {
    if let Some(sender) = &state.services.loader {
        let _ = sender.send(LoaderRequest::ReloadFonts { font, font_cjk });
    }
}

pub fn request_app_scan(state: &Nekoland, icon_theme: &str) {
    if let Some(sender) = &state.services.loader {
        let _ = sender.send(LoaderRequest::ScanApps {
            icon_theme: icon_theme.to_owned(),
        });
    }
}

pub fn request_image(state: &Nekoland, path: &Path, width: u32, height: u32) {
    if let Some(sender) = &state.services.loader {
        let _ = sender.send(LoaderRequest::LoadImage {
            path: path.to_owned(),
            width: width.max(1),
            height: height.max(1),
            fit: ImageFit::Contain,
        });
    }
}

pub fn request_icon_path(state: &Nekoland, name: &str, theme: &str) {
    if let Some(sender) = &state.services.loader {
        let _ = sender.send(LoaderRequest::ResolveIconPath {
            name: name.to_owned(),
            theme: theme.to_owned(),
        });
    }
}

pub fn request_wallpaper(
    state: &Nekoland,
    path: &Path,
    width: u32,
    height: u32,
    mode: nekoland_config::WallpaperMode,
    background: [u8; 3],
) {
    if let Some(sender) = &state.services.loader {
        let _ = sender.send(LoaderRequest::LoadWallpaper {
            path: path.to_owned(),
            width: width.max(1),
            height: height.max(1),
            mode,
            background,
        });
    }
}

pub fn request_blurred_wallpaper(
    state: &Nekoland,
    path: &Path,
    width: u32,
    height: u32,
    mode: nekoland_config::WallpaperMode,
    background: [u8; 3],
) {
    if let Some(sender) = &state.services.loader {
        let _ = sender.send(LoaderRequest::LoadBlurredWallpaper {
            path: path.to_owned(),
            width: width.max(1),
            height: height.max(1),
            mode,
            background,
        });
    }
}

impl Nekoland {
    pub(crate) fn handle_loader_event(&mut self, event: LoaderEvent) {
        match event {
            LoaderEvent::Ready {
                ui_fonts,
                font_selection,
            } => {
                apply_ui_fonts(self, ui_fonts, font_selection);
            }
            LoaderEvent::Fonts {
                ui_fonts,
                font_selection,
            } => {
                apply_ui_fonts(self, ui_fonts, font_selection);
            }
            LoaderEvent::Apps(entries) => {
                self.shell.send(nekoland_shell::apps::AppListMsg(entries));
            }
            LoaderEvent::Image(image) => {
                if self.ui.cache.accept_image(image) {
                    self.queue_all_redraws();
                } else {
                    tracing::debug!("ignored unrequested decoded image");
                }
            }
            LoaderEvent::ImageFailed { path, requested } => {
                self.ui.cache.reject_image(&path, requested);
            }
            LoaderEvent::IconPath { name, theme, path } => {
                if self.ui.cache.accept_icon_path(name, theme, path) {
                    self.queue_all_redraws();
                }
            }
            LoaderEvent::Wallpaper(image) => {
                if self.ui.cache.accept_wallpaper_image(image) {
                    self.queue_all_redraws();
                }
            }
            LoaderEvent::BlurredWallpaper(image) => {
                if self.ui.cache.accept_wallpaper_image(image) {
                    self.queue_all_redraws();
                }
            }
        }
    }

    fn queue_all_redraws(&mut self) {
        let outputs: Vec<_> = self.outputs.iter().map(|(entity, _)| *entity).collect();
        for output in outputs {
            self.queue_redraw(output);
        }
    }
}

fn load_fonts(config: &FontConfig) -> (nekoland_ui::FontSet, nekoland_ui::FontSelection) {
    let mut db = fontdb::Database::new();
    if config.test_font {
        if let Some(bytes) = load_test_font_bytes() {
            db.load_font_data(bytes);
        }
        db.set_sans_serif_family("DejaVu Sans");
        db.load_system_fonts();
    } else {
        db.load_system_fonts();
        if db.is_empty() {
            if let Some(bytes) = load_test_font_bytes() {
                db.load_font_data(bytes);
            }
            db.set_sans_serif_family("DejaVu Sans");
        } else {
            db.set_sans_serif_family(config.font.clone());
        }
    }
    let requested = if config.test_font {
        "DejaVu Sans"
    } else {
        config.font.as_str()
    };
    let mut mmaps: HashMap<PathBuf, FontBytes> = HashMap::new();
    let (regular, latin_path) = face_and_path(&db, &mut mmaps, requested, false);
    let (bold, latin_bold_path) = face_and_path(&db, &mut mmaps, requested, true);
    let (cjk_regular, cjk_path) = face_and_path_family(&db, &mut mmaps, &config.font_cjk, false);
    let cjk_bold_path = path_for_family(&db, &config.font_cjk, true);
    let load_cjk_bold = match (&cjk_path, &cjk_bold_path) {
        (Some(regular_path), Some(bold_path)) if regular_path != bold_path => {
            std::fs::metadata(bold_path)
                .map(|meta| meta.len() <= MAX_SEPARATE_CJK_BOLD_BYTES)
                .unwrap_or(false)
        }
        _ => true,
    };
    let (cjk_bold, cjk_bold_selected) = if load_cjk_bold {
        face_and_path_family(&db, &mut mmaps, &config.font_cjk, true)
    } else {
        (None, None)
    };
    let set = nekoland_ui::FontSet {
        regular: regular.or_else(|| cjk_regular.clone()),
        bold: bold.or_else(|| cjk_bold.clone()),
        cjk_regular,
        cjk_bold,
    };
    let selection = nekoland_ui::FontSelection {
        latin: latin_path,
        latin_bold: latin_bold_path,
        cjk: cjk_path,
        cjk_bold: cjk_bold_selected,
    };
    (set, selection)
}

fn face_and_path(
    db: &fontdb::Database,
    mmaps: &mut HashMap<PathBuf, FontBytes>,
    family: &str,
    bold: bool,
) -> (Option<nekoland_ui::FontFace>, Option<PathBuf>) {
    face_and_path_families(
        db,
        mmaps,
        &[fontdb::Family::Name(family), fontdb::Family::SansSerif],
        bold,
    )
}

fn face_and_path_family(
    db: &fontdb::Database,
    mmaps: &mut HashMap<PathBuf, FontBytes>,
    family: &str,
    bold: bool,
) -> (Option<nekoland_ui::FontFace>, Option<PathBuf>) {
    face_and_path_families(db, mmaps, &[fontdb::Family::Name(family)], bold)
}

fn map_font_file(mmaps: &mut HashMap<PathBuf, FontBytes>, path: &Path) -> Option<FontBytes> {
    if let Some(existing) = mmaps.get(path) {
        return Some(existing.clone());
    }
    let map = unsafe { memmap2::Mmap::map(&std::fs::File::open(path).ok()?) }.ok()?;
    let arc: FontBytes = Arc::new(map);
    mmaps.insert(path.to_path_buf(), arc.clone());
    Some(arc)
}

fn face_and_path_families(
    db: &fontdb::Database,
    mmaps: &mut HashMap<PathBuf, FontBytes>,
    families: &[fontdb::Family],
    bold: bool,
) -> (Option<nekoland_ui::FontFace>, Option<PathBuf>) {
    use fontdb::{Query, Stretch, Style};
    let query = Query {
        families,
        weight: if bold {
            fontdb::Weight::BOLD
        } else {
            fontdb::Weight::NORMAL
        },
        stretch: Stretch::Normal,
        style: Style::Normal,
    };
    let Some(id) = db.query(&query) else {
        return (None, None);
    };
    let Some(face) = db.face(id) else {
        return (None, None);
    };
    let index = face.index;
    match face.source.clone() {
        fontdb::Source::File(path) | fontdb::Source::SharedFile(path, _) => {
            let loaded =
                map_font_file(mmaps, &path).map(|bytes| nekoland_ui::FontFace { bytes, index });
            (loaded, Some(path))
        }
        fontdb::Source::Binary(bytes) => (Some(nekoland_ui::FontFace { bytes, index }), None),
    }
}

fn path_for_family(db: &fontdb::Database, family: &str, bold: bool) -> Option<PathBuf> {
    use fontdb::{Query, Stretch, Style};
    let query = Query {
        families: &[fontdb::Family::Name(family)],
        weight: if bold {
            fontdb::Weight::BOLD
        } else {
            fontdb::Weight::NORMAL
        },
        stretch: Stretch::Normal,
        style: Style::Normal,
    };
    let id = db.query(&query)?;
    match db.face(id)?.source.clone() {
        fontdb::Source::File(path) | fontdb::Source::SharedFile(path, _) => Some(path),
        fontdb::Source::Binary(_) => None,
    }
}

fn apply_ui_fonts(
    state: &mut Nekoland,
    ui_fonts: nekoland_ui::FontSet,
    font_selection: nekoland_ui::FontSelection,
) {
    state.ui.set_fonts(ui_fonts);
    state.ui.font_selection = font_selection;
    state.queue_all_redraws();
}

fn svg_icon_options(fonts: &nekoland_ui::FontSet) -> resvg::usvg::Options<'static> {
    let mut options = resvg::usvg::Options::default();
    if let Some(face) = &fonts.regular {
        let database = options.fontdb_mut();
        database.load_font_source(resvg::usvg::fontdb::Source::Binary(face.bytes.clone()));
        let family = database
            .faces()
            .next()
            .and_then(|face| face.families.first())
            .map(|(name, _)| name.clone());
        if let Some(family) = family {
            database.set_serif_family(family.clone());
            database.set_sans_serif_family(family.clone());
            options.font_family = family;
        }
    }
    options
}

fn decode_image(
    path: &Path,
    requested_width: u32,
    requested_height: u32,
    fit: ImageFit,
    icon_options: &resvg::usvg::Options<'_>,
) -> Option<DecodedImage> {
    if let Some(name) = path.to_str().and_then(|path| path.strip_prefix("builtin:")) {
        let data = crate::icons::svg(name)?;
        let (width, height, rgba) = match fit {
            ImageFit::Contain => decode_svg_data(
                data.as_bytes(),
                requested_width,
                requested_height,
                icon_options,
            )?,
            ImageFit::Cover => {
                decode_svg_cover(data.as_bytes(), requested_width, requested_height)?
            }
        };
        return Some(DecodedImage {
            path: path.to_owned(),
            variant: None,
            requested: (requested_width.max(1), requested_height.max(1)),
            width,
            height,
            rgba,
        });
    }
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let (width, height, rgba) = match extension.as_str() {
        "png" => {
            let (width, height, rgba) = decode_png(path)?;
            match fit {
                ImageFit::Contain => fit_rgba(
                    width,
                    height,
                    &rgba,
                    requested_width.max(1),
                    requested_height.max(1),
                ),
                ImageFit::Cover => fit_rgba_cover(
                    width,
                    height,
                    &rgba,
                    requested_width.max(1),
                    requested_height.max(1),
                ),
            }
        }
        "svg" => match fit {
            ImageFit::Contain => decode_svg_data(
                &std::fs::read(path).ok()?,
                requested_width,
                requested_height,
                icon_options,
            )?,
            ImageFit::Cover => decode_svg_cover(
                &std::fs::read(path).ok()?,
                requested_width,
                requested_height,
            )?,
        },
        _ => return None,
    };
    Some(DecodedImage {
        path: path.to_owned(),
        variant: None,
        requested: (requested_width.max(1), requested_height.max(1)),
        width,
        height,
        rgba,
    })
}

fn decode_png(path: &Path) -> Option<(u32, u32, Vec<u8>)> {
    let file = std::fs::File::open(path).ok()?;
    let mut decoder = png::Decoder::new(std::io::BufReader::new(file));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let mut buffer = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buffer).ok()?;
    buffer.truncate(info.line_size * info.height as usize);
    let mut rgba: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => buffer,
        png::ColorType::Rgb => buffer
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|pixel| [pixel[0], pixel[1], pixel[2], 255])
            .collect(),
        png::ColorType::Grayscale => buffer
            .iter()
            .flat_map(|value| [*value, *value, *value, 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => buffer
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|pixel| [pixel[0], pixel[0], pixel[0], pixel[1]])
            .collect(),
        png::ColorType::Indexed => return None,
    };
    for [red, green, blue, alpha] in rgba.as_chunks_mut::<4>().0 {
        if *alpha != 255 {
            for channel in [red, green, blue] {
                *channel = ((u16::from(*channel) * u16::from(*alpha) + 127) / 255) as u8;
            }
        }
    }
    Some((info.width, info.height, rgba))
}

fn decode_svg_data(
    data: &[u8],
    width: u32,
    height: u32,
    options: &resvg::usvg::Options<'_>,
) -> Option<(u32, u32, Vec<u8>)> {
    let tree = resvg::usvg::Tree::from_data(data, options).ok()?;
    let source = tree.size();
    if source.width() <= 0.0 || source.height() <= 0.0 {
        return None;
    }
    let scale = (width as f32 / source.width()).min(height as f32 / source.height());
    let target_width = (source.width() * scale).ceil().max(1.0) as u32;
    let target_height = (source.height() * scale).ceil().max(1.0) as u32;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(target_width, target_height)?;
    let transform = resvg::tiny_skia::Transform::from_scale(scale, scale);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    Some((target_width, target_height, pixmap.data().to_vec()))
}

fn decode_svg_cover(data: &[u8], width: u32, height: u32) -> Option<(u32, u32, Vec<u8>)> {
    let tree = resvg::usvg::Tree::from_data(data, &resvg::usvg::Options::default()).ok()?;
    let source = tree.size();
    if source.width() <= 0.0 || source.height() <= 0.0 {
        return None;
    }
    let width = width.max(1);
    let height = height.max(1);
    let scale = (width as f32 / source.width()).max(height as f32 / source.height());
    let offset_x = (width as f32 - source.width() * scale) * 0.5;
    let offset_y = (height as f32 - source.height() * scale) * 0.5;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(width, height)?;
    let transform =
        resvg::tiny_skia::Transform::from_scale(scale, scale).post_translate(offset_x, offset_y);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    Some((width, height, pixmap.data().to_vec()))
}

/// 07 §3.1: decode the wallpaper with its configured fill mode into an
/// opaque, full-screen RGBA texture. `fill` covers and crops, `fit` keeps the
/// whole image with `background` filling the blank bands, and `center` draws
/// at 1:1 logical pixels over `background`.
fn decode_wallpaper(
    path: &Path,
    width: u32,
    height: u32,
    mode: nekoland_config::WallpaperMode,
    background: [u8; 3],
    icon_options: &resvg::usvg::Options<'_>,
) -> Option<DecodedImage> {
    use nekoland_config::WallpaperMode;
    let requested = (width.max(1), height.max(1));
    let variant = ImageVariant { mode, background };
    let uses_alpha = match mode {
        WallpaperMode::Fill => false,
        WallpaperMode::Fit | WallpaperMode::Center => true,
    };
    let (source_width, source_height, source) =
        decode_image_rgba(path, &requested, uses_alpha, icon_options)?;
    let (width, height, rgba) = match mode {
        WallpaperMode::Center => place_at_one_to_one(
            source_width,
            source_height,
            &source,
            requested.0,
            requested.1,
            background,
        ),
        WallpaperMode::Fill => scale_into(
            source_width,
            source_height,
            &source,
            requested.0,
            requested.1,
            background,
            true,
        ),
        WallpaperMode::Fit => scale_into(
            source_width,
            source_height,
            &source,
            requested.0,
            requested.1,
            background,
            false,
        ),
    };
    Some(DecodedImage {
        path: path.to_owned(),
        variant: Some(variant),
        requested,
        width,
        height,
        rgba,
    })
}

fn decode_blurred_wallpaper(
    path: &Path,
    width: u32,
    height: u32,
    mode: nekoland_config::WallpaperMode,
    background: [u8; 3],
) -> Option<DecodedImage> {
    let requested = (width.max(1), height.max(1));
    let (blur_width, blur_height) = ((requested.0 / 8).max(1), (requested.1 / 8).max(1));
    let small = decode_wallpaper(
        path,
        blur_width,
        blur_height,
        mode,
        background,
        &Default::default(),
    )?;
    let blurred = box_blur_rgba(small.width, small.height, &small.rgba, 2);
    let blurred = brighten_rgba(&blurred);
    Some(DecodedImage {
        path: PathBuf::from(format!("{}#blur", path.display())),
        variant: Some(ImageVariant { mode, background }),
        requested,
        width: small.width,
        height: small.height,
        rgba: blurred,
    })
}

/// Decode a wallpaper source to raw RGBA at its natural size. `cover` asks
/// for opaque pixels (fonts are irrelevant to the bundled scene), while the
/// centered/fitted paths keep alpha so transparent PNG/SVG pixels fall back
/// to the configured background instead of black.
fn decode_image_rgba(
    path: &Path,
    requested: &(u32, u32),
    keep_alpha: bool,
    icon_options: &resvg::usvg::Options<'_>,
) -> Option<(u32, u32, Vec<u8>)> {
    if let Some(name) = path.to_str().and_then(|path| path.strip_prefix("builtin:")) {
        let data = crate::icons::svg(name)?;
        if keep_alpha {
            return decode_svg_unscaled(data.as_bytes(), icon_options);
        }
        return decode_svg_cover(data.as_bytes(), requested.0, requested.1);
    }
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match extension.as_str() {
        "png" => decode_png(path),
        "svg" => {
            let data = std::fs::read(path).ok()?;
            if keep_alpha {
                decode_svg_unscaled(&data, icon_options)
            } else {
                decode_svg_cover(&data, requested.0, requested.1)
            }
        }
        _ => None,
    }
}

/// Rasterize an SVG at its intrinsic size without scaling.
fn decode_svg_unscaled(
    data: &[u8],
    options: &resvg::usvg::Options<'_>,
) -> Option<(u32, u32, Vec<u8>)> {
    let tree = resvg::usvg::Tree::from_data(data, options).ok()?;
    let source = tree.size();
    if source.width() <= 0.0 || source.height() <= 0.0 {
        return None;
    }
    let width = source.width().ceil().max(1.0) as u32;
    let height = source.height().ceil().max(1.0) as u32;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(width, height)?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::default(),
        &mut pixmap.as_mut(),
    );
    Some((width, height, pixmap.data().to_vec()))
}

/// Scale a source into the requested area with its aspect ratio preserved.
/// `cover` crops the overflow (`fill`); otherwise the whole image fits inside
/// and the empty bands are filled with `background`.
fn scale_into(
    source_width: u32,
    source_height: u32,
    source: &[u8],
    target_width: u32,
    target_height: u32,
    background: [u8; 3],
    cover: bool,
) -> (u32, u32, Vec<u8>) {
    if source_width == 0 || source_height == 0 {
        return (
            target_width,
            target_height,
            [background[0], background[1], background[2], 255]
                .repeat((target_width * target_height) as usize),
        );
    }
    // Fill with the background first; the copy loop below composites the
    // source (including its transparent pixels) on top.
    let mut out = vec![0u8; (target_width * target_height * 4) as usize];
    for pixel in out.as_chunks_mut::<4>().0 {
        *pixel = [background[0], background[1], background[2], 255];
    }
    let (horizontal, vertical) = (
        target_width as f64 / source_width as f64,
        target_height as f64 / source_height as f64,
    );
    let scale = if cover {
        horizontal.max(vertical)
    } else {
        horizontal.min(vertical)
    };
    let scaled_width = (source_width as f64 * scale).round().max(1.0) as u32;
    let scaled_height = (source_height as f64 * scale).round().max(1.0) as u32;
    let offset_x = (target_width as i64 - i64::from(scaled_width)) / 2;
    let offset_y = (target_height as i64 - i64::from(scaled_height)) / 2;
    let (scaled_width, _scaled_height, scaled) = fit_rgba(
        source_width,
        source_height,
        source,
        scaled_width,
        scaled_height,
    );
    let source = &scaled;
    for y in 0..target_height {
        let sy = y as i64 - offset_y;
        if sy < 0 || sy >= i64::from(scaled_height) {
            continue;
        }
        let sy = sy as u32;
        for x in 0..target_width {
            let sx = x as i64 - offset_x;
            if sx < 0 || sx >= i64::from(scaled_width) {
                continue;
            }
            let sx = sx as u32;
            let src = ((sy * scaled_width + sx) * 4) as usize;
            let dst = ((y * target_width + x) * 4) as usize;
            let alpha = u32::from(source[src + 3]);
            if alpha == 0 {
                continue;
            }
            if alpha == 255 {
                out[dst..dst + 4].copy_from_slice(&source[src..src + 4]);
            } else {
                for channel in 0..3 {
                    let pixel = u32::from(source[src + channel]);
                    out[dst + channel] = ((pixel * alpha
                        + u32::from(background[channel]) * (255 - alpha))
                        / 255) as u8;
                }
                out[dst + 3] = 255;
            }
        }
    }
    (target_width, target_height, out)
}

/// Draw the source at 1:1 logical pixels, centered, over `background`.
fn place_at_one_to_one(
    source_width: u32,
    source_height: u32,
    source: &[u8],
    target_width: u32,
    target_height: u32,
    background: [u8; 3],
) -> (u32, u32, Vec<u8>) {
    let mut out = vec![0u8; (target_width * target_height * 4) as usize];
    for pixel in out.as_chunks_mut::<4>().0 {
        *pixel = [background[0], background[1], background[2], 255];
    }
    let offset_x = (target_width as i64 - source_width as i64) / 2;
    let offset_y = (target_height as i64 - source_height as i64) / 2;
    for y in 0..source_height {
        let dy = offset_y + i64::from(y);
        if dy < 0 || dy >= i64::from(target_height) {
            continue;
        }
        for x in 0..source_width {
            let dx = offset_x + i64::from(x);
            if dx < 0 || dx >= i64::from(target_width) {
                continue;
            }
            let src = ((y * source_width + x) * 4) as usize;
            let dst = ((dy as u32 * target_width + dx as u32) * 4) as usize;
            let alpha = u32::from(source[src + 3]);
            if alpha == 0 {
                continue;
            }
            if alpha == 255 {
                out[dst..dst + 4].copy_from_slice(&source[src..src + 4]);
            } else {
                for channel in 0..3 {
                    let pixel = u32::from(source[src + channel]);
                    out[dst + channel] = ((pixel * alpha
                        + u32::from(background[channel]) * (255 - alpha))
                        / 255) as u8;
                }
                out[dst + 3] = 255;
            }
        }
    }
    (target_width, target_height, out)
}

fn brighten_rgba(rgba: &[u8]) -> Vec<u8> {
    rgba.as_chunks::<4>()
        .0
        .iter()
        .flat_map(|pixel| {
            let luma =
                (0.2126 * pixel[0] as f32 + 0.7152 * pixel[1] as f32 + 0.0722 * pixel[2] as f32)
                    .max(1.0);
            let gain = (150.0 / luma).clamp(1.0, 2.8);
            [
                (pixel[0] as f32 * gain).min(255.0) as u8,
                (pixel[1] as f32 * gain).min(255.0) as u8,
                (pixel[2] as f32 * gain).min(255.0) as u8,
                255,
            ]
        })
        .collect()
}

fn box_blur_rgba(width: u32, height: u32, rgba: &[u8], radius: u32) -> Vec<u8> {
    if width == 0 || height == 0 || radius == 0 {
        return rgba.to_vec();
    }
    let radius = radius as i32;
    let (w, h) = (width as i32, height as i32);
    let span = (radius * 2 + 1) as u32;
    let mut temp = vec![0u8; rgba.len()];
    // Horizontal 1D pass
    for y in 0..h {
        let row_base = (y * w) as usize;
        for x in 0..w {
            let mut sum = [0u32; 4];
            for dx in -radius..=radius {
                let sx = (x + dx).clamp(0, w - 1) as usize;
                let offset = (row_base + sx) * 4;
                for channel in 0..4 {
                    sum[channel] += rgba[offset + channel] as u32;
                }
            }
            let offset = (row_base + x as usize) * 4;
            for channel in 0..4 {
                temp[offset + channel] = (sum[channel] / span) as u8;
            }
        }
    }
    // Vertical 1D pass
    let mut out = vec![0u8; rgba.len()];
    for y in 0..h {
        for x in 0..w {
            let mut sum = [0u32; 4];
            for dy in -radius..=radius {
                let sy = (y + dy).clamp(0, h - 1) as usize;
                let offset = (sy * w as usize + x as usize) * 4;
                for channel in 0..4 {
                    sum[channel] += temp[offset + channel] as u32;
                }
            }
            let offset = ((y * w + x) * 4) as usize;
            for channel in 0..4 {
                out[offset + channel] = (sum[channel] / span) as u8;
            }
        }
    }
    out
}

fn fit_rgba(
    width: u32,
    height: u32,
    rgba: &[u8],
    max_width: u32,
    max_height: u32,
) -> (u32, u32, Vec<u8>) {
    if width == 0 || height == 0 {
        return (1, 1, vec![0; 4]);
    }
    let scale = (max_width as f64 / width as f64).min(max_height as f64 / height as f64);
    let target_width = ((width as f64 * scale).round() as u32).max(1);
    let target_height = ((height as f64 * scale).round() as u32).max(1);
    if target_width == width && target_height == height {
        return (width, height, rgba.to_vec());
    }
    let mut out = vec![0; target_width as usize * target_height as usize * 4];
    for y in 0..target_height {
        let sy = (y as f64 + 0.5) * height as f64 / target_height as f64 - 0.5;
        let y0 = sy.floor().clamp(0.0, height as f64 - 1.0) as u32;
        let y1 = (y0 + 1).min(height - 1);
        let fy = (sy - y0 as f64).clamp(0.0, 1.0);
        for x in 0..target_width {
            let sx = (x as f64 + 0.5) * width as f64 / target_width as f64 - 0.5;
            let x0 = sx.floor().clamp(0.0, width as f64 - 1.0) as u32;
            let x1 = (x0 + 1).min(width - 1);
            let fx = (sx - x0 as f64).clamp(0.0, 1.0);
            let p00 = ((y0 * width + x0) * 4) as usize;
            let p10 = ((y0 * width + x1) * 4) as usize;
            let p01 = ((y1 * width + x0) * 4) as usize;
            let p11 = ((y1 * width + x1) * 4) as usize;
            let output = ((y * target_width + x) * 4) as usize;
            for channel in 0..4 {
                let top = rgba[p00 + channel] as f64 * (1.0 - fx) + rgba[p10 + channel] as f64 * fx;
                let bottom =
                    rgba[p01 + channel] as f64 * (1.0 - fx) + rgba[p11 + channel] as f64 * fx;
                out[output + channel] =
                    (top * (1.0 - fy) + bottom * fy).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    (target_width, target_height, out)
}

fn fit_rgba_cover(
    width: u32,
    height: u32,
    rgba: &[u8],
    target_width: u32,
    target_height: u32,
) -> (u32, u32, Vec<u8>) {
    let target_width = target_width.max(1);
    let target_height = target_height.max(1);
    if width == 0 || height == 0 {
        return (
            target_width,
            target_height,
            vec![0; (target_width * target_height * 4) as usize],
        );
    }
    let scale = (target_width as f64 / width as f64).max(target_height as f64 / height as f64);
    let scaled_width = width as f64 * scale;
    let scaled_height = height as f64 * scale;
    let offset_x = (scaled_width - target_width as f64) * 0.5;
    let offset_y = (scaled_height - target_height as f64) * 0.5;
    let mut out = vec![0; (target_width * target_height * 4) as usize];
    for y in 0..target_height {
        let sy = (y as f64 + 0.5 + offset_y) / scale - 0.5;
        let sy = sy.clamp(0.0, height as f64 - 1.0);
        let y0 = sy.floor() as u32;
        let y1 = (y0 + 1).min(height - 1);
        let fy = (sy - y0 as f64).clamp(0.0, 1.0);
        for x in 0..target_width {
            let sx = (x as f64 + 0.5 + offset_x) / scale - 0.5;
            let sx = sx.clamp(0.0, width as f64 - 1.0);
            let x0 = sx.floor() as u32;
            let x1 = (x0 + 1).min(width - 1);
            let fx = (sx - x0 as f64).clamp(0.0, 1.0);
            let p00 = ((y0 * width + x0) * 4) as usize;
            let p10 = ((y0 * width + x1) * 4) as usize;
            let p01 = ((y1 * width + x0) * 4) as usize;
            let p11 = ((y1 * width + x1) * 4) as usize;
            let output = ((y * target_width + x) * 4) as usize;
            for channel in 0..4 {
                let top = rgba[p00 + channel] as f64 * (1.0 - fx) + rgba[p10 + channel] as f64 * fx;
                let bottom =
                    rgba[p01 + channel] as f64 * (1.0 - fx) + rgba[p11 + channel] as f64 * fx;
                out[output + channel] =
                    (top * (1.0 - fy) + bottom * fy).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    (target_width, target_height, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn svg_icons_render_embedded_png_data() {
        let data = br#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="1" height="1">
            <image width="1" height="1" xlink:href="data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVQI12P4z8DwHwAFAAH/cpxSZwAAAABJRU5ErkJggg=="/>
        </svg>"#;
        let (_, _, pixels) = decode_svg_data(data, 1, 1, &Default::default()).unwrap();
        assert_eq!(pixels, [255, 0, 0, 255]);
    }

    #[test]
    fn svg_icons_with_only_text_use_the_loaded_font() {
        let fonts = nekoland_ui::FontSet {
            regular: Some(nekoland_ui::FontFace {
                bytes: Arc::new(load_test_font_bytes().unwrap()),
                index: 0,
            }),
            ..Default::default()
        };
        let data = br#"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32"><text x="4" y="24" font-size="24" font-family="Missing">X</text></svg>"#;
        let (_, _, pixels) = decode_svg_data(data, 32, 32, &svg_icon_options(&fonts)).unwrap();
        assert!(
            pixels
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[3] == 255)
        );
    }

    #[test]
    fn png_icons_are_premultiplied_before_resampling() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("icon.png");
        let mut encoder = png::Encoder::new(std::fs::File::create(&path).unwrap(), 2, 1);
        encoder.set_color(png::ColorType::Rgba);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&[255, 0, 255, 0, 255, 128, 0, 128])
            .unwrap();
        assert_eq!(decode_png(&path).unwrap().2, [0, 0, 0, 0, 128, 64, 0, 128]);
    }

    #[test]
    fn image_fit_preserves_aspect_ratio() {
        let rgba = vec![255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255];
        let (width, height, rgba) = fit_rgba(3, 1, &rgba, 2, 2);
        assert_eq!((width, height), (2, 1));
        assert_eq!(rgba.len(), 8);
    }

    #[test]
    fn missing_cjk_family_is_not_silently_replaced_by_latin() {
        let mut db = fontdb::Database::new();
        db.load_font_data(load_test_font_bytes().expect("test font exists"));
        db.set_sans_serif_family("DejaVu Sans");
        let mut mmaps = HashMap::new();
        assert!(
            face_and_path(&db, &mut mmaps, "DejaVu Sans", false)
                .0
                .is_some(),
            "the test needs a usable Latin face"
        );
        assert_eq!(
            face_and_path_family(&db, &mut mmaps, "Noto Sans CJK SC", false).0,
            None,
            "a missing CJK family must not fall back to the Latin family",
        );
    }

    #[test]
    fn duplicate_font_file_mappings_share_one_mmap_arc() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fonts/DejaVuSans.ttf");
        let mut mmaps = HashMap::new();
        let first = map_font_file(&mut mmaps, &path).expect("first mmap");
        let second = map_font_file(&mut mmaps, &path).expect("second mmap");
        assert!(
            Arc::ptr_eq(&first, &second),
            "faces from the same font file must share one Mmap allocation"
        );
    }

    #[test]
    fn wallpaper_fill_covers_the_output_without_background_bands() {
        use nekoland_config::WallpaperMode;
        // The builtin wallpaper is 1600x1000; covering 640x480 crops the
        // sides and leaves no background color anywhere.
        let image = decode_wallpaper(
            Path::new("builtin:wallpaper"),
            640,
            480,
            WallpaperMode::Fill,
            [0xff, 0x00, 0xff],
            &Default::default(),
        )
        .expect("builtin wallpaper covers");
        assert_eq!((image.width, image.height), (640, 480));
        // The builtin scene has no magenta in it; a straight cover never
        // shows the background color.
        assert!(
            image
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| !(pixel[0] > 240 && pixel[1] < 20 && pixel[2] > 240)),
            "fill mode leaked the background color"
        );
        assert!(
            image
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| pixel[3] == 255),
            "fill wallpaper must stay opaque"
        );
    }

    #[test]
    fn wallpaper_fit_fills_the_blank_bands_with_the_background_color() {
        use nekoland_config::WallpaperMode;
        // The builtin wallpaper is 1600x1000; fitting it into a square keeps
        // the whole image and paints the top/bottom bands in #202124.
        let image = decode_wallpaper(
            Path::new("builtin:wallpaper"),
            160,
            160,
            WallpaperMode::Fit,
            [0x20, 0x21, 0x24],
            &Default::default(),
        )
        .expect("builtin wallpaper fits");
        assert_eq!((image.width, image.height), (160, 160));
        assert_eq!(image.rgba.len(), 160 * 160 * 4);
        // The fitted image occupies rows 30..130; the rest is background.
        let top = &image.rgba[0..4];
        assert_eq!(top, [0x20, 0x21, 0x24, 255]);
        let bottom = &image.rgba[(159 * 160) * 4..(159 * 160 + 1) * 4];
        assert_eq!(bottom, [0x20, 0x21, 0x24, 255]);
        // The whole texture stays opaque (13 R-PERF-3).
        assert!(
            image
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| pixel[3] == 255),
            "fitted wallpaper must stay opaque"
        );
        // The image content differs from the background somewhere mid-frame.
        let middle = &image.rgba[(80 * 160 + 20) * 4..(80 * 160 + 21) * 4];
        assert_ne!(middle, [0x20, 0x21, 0x24, 255]);
    }

    #[test]
    fn wallpaper_center_draws_at_one_to_one_with_a_background() {
        use nekoland_config::WallpaperMode;
        let image = decode_wallpaper(
            Path::new("builtin:wallpaper"),
            1920,
            1080,
            WallpaperMode::Center,
            [0, 0, 0],
            &Default::default(),
        )
        .expect("builtin wallpaper centers");
        assert_eq!((image.width, image.height), (1920, 1080));
        // The 1600x1000 source sits at (160, 40) and the rest is the
        // background color.
        assert_eq!(&image.rgba[0..4], [0, 0, 0, 255]);
        let inside = &image.rgba[((40 + 500) * 1920 + 800) * 4..((40 + 500) * 1920 + 801) * 4];
        assert_ne!(inside, [0, 0, 0, 255]);
        assert_eq!(
            image.variant,
            Some(ImageVariant {
                mode: WallpaperMode::Center,
                background: [0, 0, 0],
            })
        );
    }

    #[test]
    fn blurred_wallpaper_keeps_blur_key_and_one_eighth_resolution() {
        let image = decode_blurred_wallpaper(
            Path::new("builtin:wallpaper"),
            1280,
            800,
            nekoland_config::WallpaperMode::Fill,
            [32, 33, 36],
        )
        .expect("builtin blurred wallpaper decodes");
        assert_eq!(image.path, PathBuf::from("builtin:wallpaper#blur"));
        assert_eq!(image.requested, (1280, 800));
        assert_eq!((image.width, image.height), (160, 100));
        assert_eq!(image.rgba.len(), 160 * 100 * 4);
        assert_eq!(
            image.variant,
            Some(ImageVariant {
                mode: nekoland_config::WallpaperMode::Fill,
                background: [32, 33, 36],
            })
        );
    }
}
