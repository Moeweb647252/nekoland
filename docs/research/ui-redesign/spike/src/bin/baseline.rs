//! Size baseline: the same smithay renderer code without egui.
use smithay::backend::{
    allocator::Fourcc,
    egl::{EGLContext, EGLDisplay, native::EGLSurfacelessDisplay},
    renderer::{Bind, Color32F, ExportMem, Frame, Offscreen, Renderer, gles::{GlesRenderer, GlesTexture}},
};
use smithay::utils::{Rectangle, Size, Transform};

fn main() -> anyhow::Result<()> {
    let display = unsafe { EGLDisplay::new(EGLSurfacelessDisplay)? };
    let context = EGLContext::new(&display)?;
    let mut renderer = unsafe { GlesRenderer::new(context)? };
    let mut tex: GlesTexture = renderer.create_buffer(Fourcc::Abgr8888, Size::from((64, 64)))?;
    {
        let mut target = renderer.bind(&mut tex)?;
        let mut frame = renderer.render(&mut target, Size::from((64, 64)), Transform::Normal)?;
        frame.clear(Color32F::new(1.0, 0.0, 0.0, 1.0), &[Rectangle::from_size(Size::from((64, 64)))])?;
        let _ = frame.finish()?;
    }
    let target = renderer.bind(&mut tex)?;
    let m = renderer.copy_framebuffer(&target, Rectangle::from_size(Size::from((64, 64))), Fourcc::Abgr8888)?;
    drop(target);
    let data = renderer.map_texture(&m)?;
    // link resvg too (nekoland already depends on it), so the size delta is egui only
    let svg = std::fs::read("icons/wifi.svg").unwrap_or_default();
    if let Ok(tree) = resvg::usvg::Tree::from_data(&svg, &resvg::usvg::Options::default()) {
        let mut pm = resvg::tiny_skia::Pixmap::new(24, 24).unwrap();
        resvg::render(&tree, resvg::tiny_skia::Transform::identity(), &mut pm.as_mut());
        println!("{}", pm.data()[0]);
    }
    let mm = unsafe { memmap2::Mmap::map(&std::fs::File::open("icons/wifi.svg")?)? };
    println!("{}", mm.len());
    let file = std::fs::File::create("baseline.png")?;
    let mut enc = png::Encoder::new(file, 64, 64);
    enc.set_color(png::ColorType::Rgba);
    enc.write_header()?.write_image_data(data)?;
    Ok(())
}
