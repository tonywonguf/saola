//! handy-glow: a Siri-style glow around the screen edges while Handy records.
//!
//! It watches the microphone with `pactl subscribe`. While a capture stream named
//! "[handy]" exists, it puts a click-through overlay on every monitor and draws a
//! flowing glow with a GPU shader. When the stream ends, the glow fades out and the
//! overlay is removed, so nothing is drawn while Handy is idle.
//!
//! Usage: handy-glow          follow Handy
//!        handy-glow --demo   always on, for tests

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::ptr::NonNull;
use std::thread;
use std::time::{Duration, Instant};

use raw_window_handle::{
    RawDisplayHandle, RawWindowHandle, WaylandDisplayHandle, WaylandWindowHandle,
};
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, Region},
    delegate_compositor, delegate_layer, delegate_output, delegate_registry,
    output::{OutputHandler, OutputState},
    reexports::{
        calloop::{
            channel,
            timer::{TimeoutAction, Timer},
            EventLoop, LoopHandle,
        },
        calloop_wayland_source::WaylandSource,
    },
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    shell::{
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
            LayerSurfaceConfigure,
        },
        WaylandSurface,
    },
};
use wayland_client::{
    globals::registry_queue_init,
    protocol::{wl_output, wl_surface},
    Connection, Proxy, QueueHandle,
};

/// Handy shows up on the microphone as "PipeWire ALSA [handy]".
const MATCH: &str = "[handy]";
/// Time between frames while the glow shows (30 frames per second).
const FRAME: Duration = Duration::from_millis(33);
const FADE_IN: f32 = 0.25; // seconds
const FADE_OUT: f32 = 0.35; // seconds
/// Glow depth into the screen, in pixels, before the wobble.
const DEPTH: f32 = 60.0;

/// GPU objects, made once at the first show and kept for later shows.
struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    bind_group: wgpu::BindGroup,
    params: wgpu::Buffer,
    format: wgpu::TextureFormat,
    alpha_mode: wgpu::CompositeAlphaMode,
}

impl Gpu {
    fn new(instance: &wgpu::Instance, surface: &wgpu::Surface) -> Gpu {
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: Some(surface),
            force_fallback_adapter: false,
        }))
        .expect("handy-glow: no GPU adapter");
        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("handy-glow"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::downlevel_webgl2_defaults()
                    .using_resolution(adapter.limits()),
                memory_hints: wgpu::MemoryHints::MemoryUsage,
            },
            None,
        ))
        .expect("handy-glow: no GPU device");

        let caps = surface.get_capabilities(&adapter);
        // The colors are already in sRGB, so use a plain (non-sRGB) format.
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .unwrap_or(caps.formats[0]);
        let alpha_mode = if caps.alpha_modes.contains(&wgpu::CompositeAlphaMode::PreMultiplied) {
            wgpu::CompositeAlphaMode::PreMultiplied
        } else {
            caps.alpha_modes[0]
        };

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("glow"),
            source: wgpu::ShaderSource::Wgsl(include_str!("glow.wgsl").into()),
        });
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("params"),
            size: 32,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: params.as_entire_binding() }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("glow"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs_main",
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_main",
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        Gpu { device, queue, pipeline, bind_group, params, format, alpha_mode }
    }

    fn configure(&self, surface: &wgpu::Surface, width: u32, height: u32) {
        surface.configure(
            &self.device,
            &wgpu::SurfaceConfiguration {
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                format: self.format,
                width,
                height,
                // The timer sets the pace, so do not wait for the screen here.
                present_mode: wgpu::PresentMode::AutoNoVsync,
                alpha_mode: self.alpha_mode,
                view_formats: vec![],
                desired_maximum_frame_latency: 1,
            },
        );
    }

    fn draw(&self, glow: &Glow, time: f32, level: f32) {
        let frame = match glow.surface.get_current_texture() {
            Ok(frame) => frame,
            Err(_) => {
                self.configure(&glow.surface, glow.width, glow.height);
                return;
            }
        };
        let values = [glow.width as f32, glow.height as f32, time, level, DEPTH, 0.0, 0.0, 0.0];
        let mut bytes = [0u8; 32];
        for (i, v) in values.iter().enumerate() {
            bytes[i * 4..i * 4 + 4].copy_from_slice(&v.to_ne_bytes());
        }
        self.queue.write_buffer(&self.params, 0, &bytes);
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit(Some(encoder.finish()));
        frame.present();
    }
}

/// One overlay on one monitor. `surface` is listed first, so it is dropped
/// before the Wayland layer surface that it draws into.
struct Glow {
    surface: wgpu::Surface<'static>,
    layer: LayerSurface,
    output: wl_output::WlOutput,
    width: u32,
    height: u32,
    configured: bool,
}

struct App {
    registry_state: RegistryState,
    output_state: OutputState,
    compositor: CompositorState,
    layer_shell: LayerShell,
    conn: Connection,
    qh: QueueHandle<App>,
    handle: LoopHandle<'static, App>,
    /// Made at the first show, so the GPU driver is not loaded while Handy is never used.
    instance: Option<wgpu::Instance>,
    gpu: Option<Gpu>,
    glows: Vec<Glow>,
    active: bool,
    level: f32,
    t0: Instant,
    last: Instant,
    ticking: bool,
}

impl App {
    /// Put an overlay on every monitor.
    fn show(&mut self) {
        let outputs: Vec<_> = self.output_state.outputs().collect();
        for output in outputs {
            if self.glows.iter().any(|g| g.output == output) {
                continue;
            }
            let surface = self.compositor.create_surface(&self.qh);
            let layer = self.layer_shell.create_layer_surface(
                &self.qh,
                surface,
                Layer::Overlay,
                Some("handy-glow"),
                Some(&output),
            );
            layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
            layer.set_exclusive_zone(-1);
            layer.set_keyboard_interactivity(KeyboardInteractivity::None);
            layer.set_size(0, 0);
            // An empty input region makes the overlay click-through.
            if let Ok(region) = Region::new(&self.compositor) {
                layer.wl_surface().set_input_region(Some(region.wl_region()));
            }
            layer.commit();

            let display = NonNull::new(self.conn.backend().display_ptr() as *mut _)
                .expect("handy-glow: no Wayland display pointer");
            let window = NonNull::new(layer.wl_surface().id().as_ptr() as *mut _)
                .expect("handy-glow: no Wayland surface pointer");
            let target = wgpu::SurfaceTargetUnsafe::RawHandle {
                raw_display_handle: RawDisplayHandle::Wayland(WaylandDisplayHandle::new(display)),
                raw_window_handle: RawWindowHandle::Wayland(WaylandWindowHandle::new(window)),
            };
            // Safe because the Glow keeps the layer surface alive for as long as this surface.
            let instance = self.instance.get_or_insert_with(|| {
                wgpu::Instance::new(wgpu::InstanceDescriptor {
                    backends: wgpu::Backends::VULKAN | wgpu::Backends::GL,
                    ..Default::default()
                })
            });
            let surface = unsafe { instance.create_surface_unsafe(target) }
                .expect("handy-glow: cannot make a GPU surface");
            self.glows.push(Glow { surface, layer, output, width: 0, height: 0, configured: false });
        }
    }

    fn set_active(&mut self, on: bool) {
        if on == self.active {
            return;
        }
        self.active = on;
        if on {
            self.show();
        }
        if !self.ticking {
            self.ticking = true;
            self.last = Instant::now();
            let _ = self.handle.insert_source(Timer::immediate(), |_, _, app| {
                if app.tick() {
                    TimeoutAction::ToDuration(FRAME)
                } else {
                    TimeoutAction::Drop
                }
            });
        }
    }

    /// One frame. Returns false when the glow has faded out and the timer can stop.
    fn tick(&mut self) -> bool {
        let now = Instant::now();
        let dt = (now - self.last).as_secs_f32();
        self.last = now;
        if self.active {
            self.level = (self.level + dt / FADE_IN).min(1.0);
            if self.glows.len() < self.output_state.outputs().count() {
                self.show();
            }
        } else {
            self.level = (self.level - dt / FADE_OUT).max(0.0);
        }
        if !self.active && self.level <= 0.0 {
            // Remove the overlays, so nothing is drawn while Handy is idle.
            self.glows.clear();
            self.ticking = false;
            return false;
        }
        if let Some(gpu) = &self.gpu {
            let time = (now - self.t0).as_secs_f32();
            for glow in self.glows.iter().filter(|g| g.configured) {
                gpu.draw(glow, time, self.level);
            }
        }
        true
    }

    /// Ask PipeWire whether Handy has the microphone open.
    fn check_mic(&mut self) {
        let on = Command::new("pactl")
            .args(["list", "source-outputs"])
            .stderr(Stdio::null())
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).contains(MATCH))
            .unwrap_or(false);
        self.set_active(on);
    }
}

/// Watch PipeWire for microphone streams that start or stop, on a separate thread.
fn watch_mic(tx: channel::Sender<()>) {
    thread::spawn(move || loop {
        if let Ok(mut child) = Command::new("pactl")
            .arg("subscribe")
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        {
            if tx.send(()).is_err() {
                return;
            }
            if let Some(out) = child.stdout.take() {
                for line in BufReader::new(out).lines().map_while(Result::ok) {
                    if line.contains("source-output") && tx.send(()).is_err() {
                        return;
                    }
                }
            }
            let _ = child.wait();
        }
        thread::sleep(Duration::from_secs(1));
    });
}

impl LayerShellHandler for App {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        self.glows.retain(|g| g.layer.wl_surface() != layer.wl_surface());
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _: u32,
    ) {
        let Some(i) = self.glows.iter().position(|g| g.layer.wl_surface() == layer.wl_surface())
        else {
            return;
        };
        let (width, height) = configure.new_size;
        if width == 0 || height == 0 {
            return;
        }
        if self.gpu.is_none() {
            let instance = self.instance.as_ref().expect("handy-glow: no GPU instance");
            self.gpu = Some(Gpu::new(instance, &self.glows[i].surface));
        }
        let gpu = self.gpu.as_ref().unwrap();
        let glow = &mut self.glows[i];
        glow.width = width;
        glow.height = height;
        glow.configured = true;
        gpu.configure(&glow.surface, width, height);
    }
}

impl CompositorHandler for App {
    fn scale_factor_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: i32) {}
    fn transform_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: wl_output::Transform) {}
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {}
    fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
    fn surface_leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
}

impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        if self.active {
            self.show();
        }
    }
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, output: wl_output::WlOutput) {
        self.glows.retain(|g| g.output != output);
    }
}

impl ProvidesRegistryState for App {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }
    registry_handlers![OutputState];
}

delegate_compositor!(App);
delegate_output!(App);
delegate_layer!(App);
delegate_registry!(App);

fn main() {
    let demo = std::env::args().any(|a| a == "--demo");
    let conn = Connection::connect_to_env().expect("handy-glow: no Wayland display");
    let (globals, event_queue) = registry_queue_init(&conn).expect("handy-glow: no registry");
    let qh = event_queue.handle();
    let mut event_loop: EventLoop<App> = EventLoop::try_new().expect("handy-glow: no event loop");
    WaylandSource::new(conn.clone(), event_queue)
        .insert(event_loop.handle())
        .expect("handy-glow: cannot watch Wayland");

    let mut app = App {
        registry_state: RegistryState::new(&globals),
        output_state: OutputState::new(&globals, &qh),
        compositor: CompositorState::bind(&globals, &qh).expect("handy-glow: no wl_compositor"),
        layer_shell: LayerShell::bind(&globals, &qh).expect("handy-glow: no layer shell"),
        conn,
        qh,
        handle: event_loop.handle(),
        instance: None,
        gpu: None,
        glows: Vec::new(),
        active: false,
        level: 0.0,
        t0: Instant::now(),
        last: Instant::now(),
        ticking: false,
    };

    if demo {
        app.set_active(true);
    } else {
        let (tx, rx) = channel::channel();
        event_loop
            .handle()
            .insert_source(rx, |event, _, app: &mut App| {
                if let channel::Event::Msg(()) = event {
                    app.check_mic();
                }
            })
            .expect("handy-glow: cannot watch the microphone");
        watch_mic(tx);
    }

    loop {
        event_loop.dispatch(None, &mut app).expect("handy-glow: event loop failed");
    }
}
