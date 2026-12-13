use std::time::Duration;

use smithay::{
    backend::{
        egl::{EGLContext, EGLDisplay, native::EGLSurfacelessDisplay},
        renderer::{
            Bind, Offscreen, Renderer, Texture,
            damage::OutputDamageTracker,
            gles::{GlesRenderer, GlesTexture},
        },
    },
    output::{Mode, Output, PhysicalProperties, Scale, Subpixel},
    utils::{Buffer as BufferCoord, Physical, Rectangle, Size, Transform},
};

use nekoland_shell::geometry::Scale120;

fn buffer_age(frames_presented: u64) -> usize {
    if frames_presented >= 2 { 2 } else { 0 }
}

pub struct HeadlessOutput {
    pub name: String,
    pub touch: bool,
    pub physical_size: Size<i32, Physical>,
    pub render_size: Size<i32, Physical>,
    pub refresh: Duration,
    pub scale: Scale120,
    pub transform: Transform,
    pub textures: [GlesTexture; 2],
    pub current: usize,
    pub front: usize,
    pub damage: OutputDamageTracker,
    pub age: usize,
    pub frames_rendered: u64,
    pub frames_skipped: u64,
    pub cpu_us_total: u64,
    pub cpu_us_max: u64,
    pub last_vblank: Option<Duration>,
}

impl HeadlessOutput {
    pub fn new(
        renderer: &mut GlesRenderer,
        name: String,
        touch: bool,
        size_px: Size<i32, Physical>,
        refresh_mhz: u32,
        scale: f64,
    ) -> Result<Self, smithay::backend::renderer::gles::GlesError> {
        let physical_size = size_px;
        let render_size = Transform::Normal.transform_size(physical_size);
        let format = smithay::backend::allocator::Fourcc::Xrgb8888;
        let buffer_size: Size<i32, BufferCoord> = Size::from((render_size.w, render_size.h));
        let first = renderer.create_buffer(format, buffer_size)?;
        let second = renderer.create_buffer(format, buffer_size)?;
        Ok(Self {
            name,
            touch,
            physical_size,
            render_size,
            refresh: Duration::from_micros(1_000_000_000 / refresh_mhz.max(1) as u64),
            scale: Scale120::from_f64(scale),
            transform: Transform::Normal,
            textures: [first, second],
            current: 0,
            front: 0,
            // Headless textures are kept in logical orientation so screenshots
            // and image-copy captures do not depend on the output transform.
            // Applying the transform here as well would rotate the scene into
            // the physical orientation and clip it against the logical buffer.
            damage: OutputDamageTracker::new(render_size, scale, Transform::Normal),
            age: 0,
            frames_rendered: 0,
            frames_skipped: 0,
            cpu_us_total: 0,
            cpu_us_max: 0,
            last_vblank: None,
        })
    }

    pub fn next_frame(&mut self) -> &mut GlesTexture {
        let back = 1 - self.front;
        self.current = back;
        self.age = self.back_buffer_age();
        &mut self.textures[back]
    }

    pub fn back_buffer_age(&self) -> usize {
        buffer_age(self.frames_rendered)
    }

    pub fn present_frame(&mut self) {
        self.front = self.current;
    }

    pub fn current_texture(&self) -> &GlesTexture {
        &self.textures[self.front]
    }

    pub fn set_transform(
        &mut self,
        renderer: &mut GlesRenderer,
        transform: Transform,
    ) -> Result<(), smithay::backend::renderer::gles::GlesError> {
        if self.transform == transform {
            return Ok(());
        }
        let render_size = transform.transform_size(self.physical_size);
        let format = smithay::backend::allocator::Fourcc::Xrgb8888;
        let buffer_size: Size<i32, BufferCoord> = Size::from((render_size.w, render_size.h));
        let first = renderer.create_buffer(format, buffer_size)?;
        let second = renderer.create_buffer(format, buffer_size)?;
        self.transform = transform;
        self.render_size = render_size;
        self.textures = [first, second];
        self.current = 0;
        self.front = 0;
        self.damage =
            OutputDamageTracker::new(self.render_size, self.scale.to_f64(), Transform::Normal);
        self.age = 0;
        self.frames_skipped = 0;
        Ok(())
    }

    pub fn set_mode(
        &mut self,
        renderer: &mut GlesRenderer,
        physical_size: Size<i32, Physical>,
        refresh_mhz: u32,
    ) -> Result<(), smithay::backend::renderer::gles::GlesError> {
        if self.physical_size == physical_size
            && self.refresh == Duration::from_micros(1_000_000_000 / refresh_mhz.max(1) as u64)
        {
            return Ok(());
        }
        let render_size = self.transform.transform_size(physical_size);
        let format = smithay::backend::allocator::Fourcc::Xrgb8888;
        let buffer_size: Size<i32, BufferCoord> = Size::from((render_size.w, render_size.h));
        let first = renderer.create_buffer(format, buffer_size)?;
        let second = renderer.create_buffer(format, buffer_size)?;
        self.physical_size = physical_size;
        self.render_size = render_size;
        self.refresh = Duration::from_micros(1_000_000_000 / refresh_mhz.max(1) as u64);
        self.textures = [first, second];
        self.current = 0;
        self.front = 0;
        self.damage =
            OutputDamageTracker::new(self.render_size, self.scale.to_f64(), Transform::Normal);
        self.age = 0;
        self.frames_skipped = 0;
        Ok(())
    }

    pub fn set_scale(&mut self, scale: f64) {
        let scale = Scale120::from_f64(scale);
        if self.scale == scale {
            return;
        }
        self.scale = scale;
        self.damage = OutputDamageTracker::new(self.render_size, scale.to_f64(), Transform::Normal);
        self.age = 0;
        self.frames_skipped = 0;
    }

    pub fn clear(&mut self, renderer: &mut GlesRenderer) -> anyhow::Result<()> {
        let size_px = self.render_size;
        let target = self.next_frame();
        let mut framebuffer = renderer.bind(target)?;
        let mut frame = renderer.render(&mut framebuffer, size_px, Transform::Normal)?;
        use smithay::backend::renderer::Frame;
        frame.clear(
            smithay::backend::renderer::Color32F::new(0.0, 0.0, 0.0, 1.0),
            &[Rectangle::from_size(size_px)],
        )?;
        drop(frame);
        drop(framebuffer);
        self.present_frame();
        self.frames_rendered = self.frames_rendered.saturating_add(1);
        Ok(())
    }

    pub fn record_frame_time(&mut self, elapsed: Duration) {
        let micros = elapsed.as_micros().min(u64::MAX as u128) as u64;
        self.cpu_us_total = self.cpu_us_total.saturating_add(micros);
        self.cpu_us_max = self.cpu_us_max.max(micros);
    }

    pub fn cpu_us_avg(&self) -> u64 {
        self.cpu_us_total / self.frames_rendered.max(1)
    }
}

pub struct HeadlessBackend {
    pub renderer: GlesRenderer,
    pub outputs: Vec<HeadlessOutput>,
    /// `[output.*].enabled = false` cache: the name and every `--output`
    /// field needed to rebuild the output on reload (06 §10).
    pub disabled_specs: Vec<(String, crate::cli::OutputSpec)>,
    _display: EGLDisplay,
}

impl HeadlessBackend {
    pub fn new(
        specs: &[crate::cli::OutputSpec],
        _clock: crate::cli::ClockKind,
    ) -> anyhow::Result<Self> {
        if specs.is_empty() {
            anyhow::bail!("headless backend needs at least one --output");
        }
        let display = unsafe { EGLDisplay::new(EGLSurfacelessDisplay)? };
        let context = EGLContext::new(&display)?;
        let mut renderer = unsafe { GlesRenderer::new(context)? };
        let mut outputs = Vec::new();
        for (index, spec) in specs.iter().enumerate() {
            let size = Size::from((spec.size_px.0 as i32, spec.size_px.1 as i32));
            outputs.push(HeadlessOutput::new(
                &mut renderer,
                format!("headless-{}", index + 1),
                spec.touch,
                size,
                spec.refresh_mhz,
                spec.scale,
            )?);
        }
        Ok(Self {
            renderer,
            outputs,
            disabled_specs: Vec::new(),
            _display: display,
        })
    }

    /// 06 §10: drop the rendered output but keep its `--output` spec so a
    /// reload can re-create it exactly. Name, spec and whether a wayland
    /// output still exists here (the bridge owns the global) travel together.
    pub fn disable_output(&mut self, name: &str) -> bool {
        let Some(position) = self.outputs.iter().position(|output| output.name == name) else {
            return false;
        };
        let output = self.outputs.remove(position);
        self.disabled_specs.push((
            output.name.clone(),
            crate::cli::OutputSpec {
                size_px: (
                    output.physical_size.w.max(0) as u32,
                    output.physical_size.h.max(0) as u32,
                ),
                refresh_mhz: (1_000_000_000 / output.refresh.as_micros().max(1)) as u32,
                scale: output.scale.to_f64(),
                touch: output.touch,
            },
        ));
        true
    }

    /// 06 §10: recreate a cached spec's output. Returns a fresh Wayland
    /// output so the bridge can re-register its global and shell entity, plus
    /// whether it carries a headless touchscreen. A failed rebuild keeps the
    /// spec cached so a later reload can retry.
    pub fn enable_output(&mut self, name: &str) -> Option<(Output, bool)> {
        let position = self
            .disabled_specs
            .iter()
            .position(|(cached, _)| cached == name)?;
        let spec = self.disabled_specs[position].1.clone();
        let size = Size::from((spec.size_px.0 as i32, spec.size_px.1 as i32));
        let output = HeadlessOutput::new(
            &mut self.renderer,
            name.to_owned(),
            spec.touch,
            size,
            spec.refresh_mhz,
            spec.scale,
        )
        .ok()?;
        self.disabled_specs.remove(position);
        self.outputs.push(output);
        let mode = Mode {
            size,
            refresh: spec.refresh_mhz as i32,
        };
        let smithay_output = Output::new(
            name.to_owned(),
            PhysicalProperties {
                size: smithay::utils::Size::from((size.w, size.h)),
                subpixel: Subpixel::Unknown,
                make: "nekoland".to_owned(),
                model: "headless".to_owned(),
                serial_number: String::new(),
            },
        );
        smithay_output.set_preferred(mode);
        smithay_output.change_current_state(
            Some(mode),
            Some(Transform::Normal),
            Some(Scale::Fractional(spec.scale)),
            Some(smithay::utils::Point::from((0, 0))),
        );
        Some((smithay_output, spec.touch))
    }

    pub fn output(&self, name: &str) -> Option<&HeadlessOutput> {
        self.outputs.iter().find(|output| output.name == name)
    }

    pub fn output_mut(&mut self, name: &str) -> Option<&mut HeadlessOutput> {
        self.outputs.iter_mut().find(|output| output.name == name)
    }
}

pub fn texture_size(texture: &GlesTexture) -> Size<i32, BufferCoord> {
    texture.size()
}

#[cfg(test)]
mod tests {
    use super::buffer_age;

    #[test]
    fn double_buffered_age_starts_unknown_then_reaches_two() {
        assert_eq!(buffer_age(0), 0);
        assert_eq!(buffer_age(1), 0);
        assert_eq!(buffer_age(2), 2);
        assert_eq!(buffer_age(3), 2);
        assert_eq!(buffer_age(100), 2);
    }
}
