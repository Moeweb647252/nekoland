//! Output creation and the initial shell projection (U0-5).

use super::*;
use nekoland_shell::geometry::Scale120;
use smithay::{
    output::{Mode, Output, PhysicalProperties, Scale, Subpixel},
    reexports::wayland_server::{DisplayHandle, backend::GlobalId},
};

pub(crate) struct OutputsInit {
    pub outputs: Vec<(Entity, Output)>,
    pub output_entities: HashMap<String, Entity>,
    pub output_globals: HashMap<String, GlobalId>,
    pub redraw: HashMap<Entity, RedrawState>,
}

struct OutputSpec {
    name: String,
    output: Output,
    mode: Mode,
    scale: f64,
    internal: bool,
}

pub(crate) fn create_outputs(
    shell: &mut nekoland_shell::Shell,
    backend: &Backend,
    dh: &DisplayHandle,
    config: &nekoland_config::Config,
) -> OutputsInit {
    let mut outputs = Vec::new();
    let mut output_entities = HashMap::new();
    let mut output_globals = HashMap::new();
    let mut redraw = HashMap::new();
    let (output_specs, mut initial_touchscreens) = collect_output_specs(backend);
    for spec in output_specs {
        let (entity, output, global) =
            spawn_output(shell, dh, config, spec, &mut initial_touchscreens);
        let name = output.name().to_string();
        outputs.push((entity, output));
        output_globals.insert(name.clone(), global);
        output_entities.insert(name, entity);
        redraw.insert(entity, RedrawState::Idle);
    }
    OutputsInit {
        outputs,
        output_entities,
        output_globals,
        redraw,
    }
}

fn collect_output_specs(
    backend: &Backend,
) -> (Vec<OutputSpec>, std::collections::BTreeSet<String>) {
    let mut initial_touchscreens = std::collections::BTreeSet::new();
    let specs = match backend {
        Backend::Headless(headless) => headless
            .outputs
            .iter()
            .map(|headless_output| {
                if headless_output.touch {
                    initial_touchscreens.insert(headless_output.name.clone());
                }
                let mode = Mode {
                    size: Size::from((
                        headless_output.physical_size.w,
                        headless_output.physical_size.h,
                    )),
                    refresh: (1_000_000_000 / headless_output.refresh.as_micros().max(1)) as i32,
                };
                let output = Output::new(
                    headless_output.name.clone(),
                    PhysicalProperties {
                        size: Size::from((
                            headless_output.physical_size.w,
                            headless_output.physical_size.h,
                        )),
                        subpixel: Subpixel::Unknown,
                        make: "nekoland".to_owned(),
                        model: "headless".to_owned(),
                        serial_number: String::new(),
                    },
                );
                OutputSpec {
                    name: headless_output.name.clone(),
                    output,
                    mode,
                    scale: headless_output.scale.to_f64(),
                    internal: true,
                }
            })
            .collect(),
        Backend::Tty(tty) => tty
            .outputs
            .iter()
            .map(|tty_output| OutputSpec {
                name: tty_output.name.clone(),
                output: tty_output.output.clone(),
                mode: tty_output.mode,
                scale: tty_output.scale,
                internal: tty_output.internal,
            })
            .collect(),
    };
    (specs, initial_touchscreens)
}

fn spawn_output(
    shell: &mut nekoland_shell::Shell,
    dh: &DisplayHandle,
    config: &nekoland_config::Config,
    spec: OutputSpec,
    initial_touchscreens: &mut std::collections::BTreeSet<String>,
) -> (Entity, Output, GlobalId) {
    let OutputSpec {
        name,
        output,
        mode,
        scale,
        internal,
    } = spec;
    let status_height = nekoland_shell::system::Density::resolve(
        config,
        initial_touchscreens.contains(&name),
        false,
    )
    .bar_height() as f64;
    let global = output.create_global::<Nekoland>(dh);
    output.change_current_state(
        Some(mode),
        Some(Transform::Normal),
        Some(Scale::Fractional(scale)),
        Some(Point::from((0, 0))),
    );
    output.set_preferred(mode);
    let entity = shell.spawn_output(
        nekoland_shell::components::OutputInfo {
            name: name.clone(),
            make: format!("{:?}", output.physical_properties().make),
            model: format!("{:?}", output.physical_properties().model),
            size_mm: (0, 0),
            internal,
        },
        nekoland_shell::components::OutputMode {
            size_px: ShellSize::new(mode.size.w as f64, mode.size.h as f64),
            refresh_mhz: mode.refresh as u32,
            scale: Scale120::from_f64(scale),
            transform: nekoland_config::Transform::Normal,
        },
        ShellPoint::ZERO,
    );
    shell.set_work_area(
        entity,
        ShellRect::new(
            0.0,
            status_height.min(mode.size.h as f64 / scale),
            mode.size.w as f64 / scale,
            (mode.size.h as f64 / scale - status_height).max(1.0),
        ),
    );
    if initial_touchscreens.remove(&name) {
        shell.add_touchscreen(format!("headless-touch:{name}"), entity);
    }
    (entity, output, global)
}
