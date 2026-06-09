use std::collections::HashSet;
use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::sync::Arc;

use minimal_pipeline_cache::{get_cache_directory, load_pipeline_cache, write_pipeline_cache};
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;
use vello::low_level::DebugLayers;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::keyboard::ModifiersState;

use vello::kurbo::{Affine, Point, Vec2};
use vello::peniko::{Color, color::palette};
use vello::util::{RenderContext, RenderSurface};
use vello::{AaConfig, Renderer, RendererOptions, Scene, low_level::BumpAllocators};

use winit::dpi::LogicalSize;
use winit::event_loop::EventLoop;
use winit::window::{Window, WindowAttributes};

use vello::wgpu::{self, PipelineCache};

struct RenderState {
    surface: RenderSurface<'static>,
    valid_surface: bool,
    window: Arc<Window>,
}

const AA_CONFIGS: [AaConfig; 3] = [AaConfig::Area, AaConfig::Msaa8, AaConfig::Msaa16];

struct VelloApp {
    context: RenderContext,
    renderers: Vec<Option<Renderer>>,
    state: Option<RenderState>,
    // Whilst suspended, we drop `render_state`, but need to keep the same window.
    #[cfg(not(target_arch = "wasm32"))]
    cached_window: Option<Arc<Window>>,

    #[cfg(not(target_arch = "wasm32"))]
    use_cpu: bool,
    #[cfg(not(target_arch = "wasm32"))]
    num_init_threads: usize,

    // scenes: Vec<ExampleScene>,
    scene: Scene,
    fragment: Scene,
    // simple_text: SimpleText,
    // images: ImageCache,
    // stats: stats::Stats,
    // stats_shown: bool,
    // TODO: Stats may be a good starting point for drawing

    base_color: Option<Color>,
    async_pipeline: bool,

    scene_complexity: Option<BumpAllocators>,

    complexity_shown: bool,
    vsync_on: bool,

    // We allow cycling through AA configs in either direction, so use a signed index
    aa_config_ix: i32,

    frame_start_time: Instant,
    start: Instant,

    // navigation_fingers are fingers which are used in the navigation 'zone' at the bottom
    // of the screen. This ensures that one press on the screen doesn't have multiple actions
    navigation_fingers: HashSet<u64>,
    transform: Affine,
    mouse_down: bool,
    prior_position: Option<Point>,
    // We allow looping left and right through the scenes, so use a signed index
    scene_ix: i32,
    complexity: usize,

    prev_scene_ix: i32,
    modifiers: ModifiersState,

    debug: DebugLayers,

    #[cfg(not(target_arch = "wasm32"))]
    cache_data: Option<(PathBuf, std::sync::mpsc::Sender<(PipelineCache, PathBuf)>)>,
}

impl ApplicationHandler<UserEvent> for VelloApp {
    #[cfg(not(target_arch = "wasm32"))]
    fn resumed(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
        let None = self.state else {
            return;
        };
        let window = self
            .cached_window
            .take()
            .unwrap_or_else(|| Arc::new(event_loop.create_window(window_attributes()).unwrap()));
        let size = window.inner_size();
        let present_mode = if self.vsync_on {
            wgpu::PresentMode::AutoVsync
        } else {
            wgpu::PresentMode::AutoNoVsync
        };
        let surface_future =
            self.context
                .create_surface(window.clone(), size.width, size.height, present_mode);
        // We need to block here, in case a Suspended event appeared
        let surface = pollster::block_on(surface_future).expect("Error creating surface");
        self.state = {
            let render_state = RenderState {
                window,
                surface,
                valid_surface: true,
            };
            self.renderers
                .resize_with(self.context.devices.len(), || None);
            let id = render_state.surface.dev_id;
            self.renderers[id].get_or_insert_with(|| {
                let device_handle = &self.context.devices[id];
                let cache = if let Some((dir, tx)) = self.cache_data.as_ref() {
                    // Safety: Hoping for the best. Given that we're using as private a cache directory as possible, it's
                    // probably fine?
                    unsafe {
                        load_pipeline_cache(
                            &device_handle.device,
                            &device_handle.adapter().get_info(),
                            dir,
                        )
                        .unwrap()
                        .map(|(cache, file)| (cache, file, tx.clone()))
                    }
                } else {
                    None
                };
                let start = Instant::now();
                let renderer = Renderer::new(
                    &device_handle.device,
                    RendererOptions {
                        use_cpu: self.use_cpu,
                        antialiasing_support: AA_CONFIGS.iter().copied().collect(),
                        num_init_threads: NonZeroUsize::new(self.num_init_threads),
                        pipeline_cache: cache.as_ref().map(|(cache, _, _)| cache.clone()),
                    },
                )
                .map_err(|e| {
                    // Pretty-print any renderer creation error using Display formatting before unwrapping.
                    anyhow::format_err!("{e}")
                })
                .expect("Failed to create renderer");
                log::info!("Creating renderer {id} took {:?}", start.elapsed());
                if let Some((cache, file, tx)) = cache {
                    drop(tx.send((cache, file)));
                }
                renderer
            });
            Some(render_state)
        };
    }

    fn window_event(
        &mut self,
        event_loop: &winit::event_loop::ActiveEventLoop,
        window_id: winit::window::WindowId,
        event: WindowEvent,
    ) {
        let Some(render_state) = &mut self.state else {
            return;
        };
        if render_state.window.id() != window_id {
            return;
        }
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            WindowEvent::KeyboardInput { event, .. } => {
                //
            }
            WindowEvent::Touch(touch) => {
                //
            }
            WindowEvent::Resized(size) => {
                if let Some(RenderState {
                    surface,
                    valid_surface,
                    window,
                }) = &mut self.state
                {
                    if size.width != 0 && size.height != 0 {
                        self.context
                            .resize_surface(surface, size.width, size.height);
                        *valid_surface = true;
                        window.request_redraw();
                    } else {
                        *valid_surface = false;
                    }
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                //
            }
            WindowEvent::MouseWheel { delta, .. } => {
                //
            }
            WindowEvent::CursorLeft { .. } => {
                //
            }
            WindowEvent::CursorMoved { position, .. } => {
                //
            }
            WindowEvent::RedrawRequested => {
                render_state.window.request_redraw();

                let Some(RenderState {
                    surface,
                    valid_surface,
                    window,
                }) = &self.state
                else {
                    return;
                };
                if !valid_surface {
                    return;
                }
                let width = surface.config.width;
                let height = surface.config.height;
                let device_handle = &self.context.devices[surface.dev_id];

                // Allow looping forever
                self.scene_ix = self.scene_ix.rem_euclid(self.scenes.len() as i32);
                self.aa_config_ix = self.aa_config_ix.rem_euclid(AA_CONFIGS.len() as i32);

                let example_scene = &mut self.scenes[self.scene_ix as usize];
                if self.prev_scene_ix != self.scene_ix {
                    self.transform = Affine::IDENTITY;
                    self.prev_scene_ix = self.scene_ix;
                    window.set_title(&format!("Vello demo - {}", example_scene.config.name));
                }
                self.fragment.reset();
                let mut scene_params = SceneParams {
                    time: self.start.elapsed().as_secs_f64(),
                    text: &mut self.simple_text,
                    images: &mut self.images,
                    resolution: None,
                    base_color: None,
                    interactive: true,
                    complexity: self.complexity,
                };
                example_scene
                    .function
                    .render(&mut self.fragment, &mut scene_params);

                // If the user specifies a base color in the CLI we use that. Otherwise we use any
                // color specified by the scene. The default is black.
                let base_color = self
                    .base_color
                    .or(scene_params.base_color)
                    .unwrap_or(palette::css::BLACK);
                let antialiasing_method = AA_CONFIGS[self.aa_config_ix as usize];
                let render_params = vello::RenderParams {
                    base_color,
                    width,
                    height,
                    antialiasing_method,
                };
                self.scene.reset();
                let mut transform = self.transform;
                if let Some(resolution) = scene_params.resolution {
                    // Automatically scale the rendering to fill as much of the window as possible
                    // TODO: Apply svg view_box, somehow
                    let scale_factor =
                        (width as f64 / resolution.x).min(height as f64 / resolution.y);
                    transform *= Affine::scale(scale_factor);
                }
                self.scene.append(&self.fragment, Some(transform));
                // Note: we don't run the async/"robust" pipeline on web, as
                // it requires more async wiring for the readback. See
                // [#vello > async on wasm](https://xi.zulipchat.com/#narrow/channel/197075-vello/topic/async.20on.20wasm/with/396685264)
                #[expect(
                    deprecated,
                    reason = "We still want to use the async pipeline for the debug layers"
                )]
                if self.async_pipeline && cfg!(not(target_arch = "wasm32")) {
                    self.scene_complexity = vello::util::block_on_wgpu(
                        &device_handle.device,
                        self.renderers[surface.dev_id]
                            .as_mut()
                            .unwrap()
                            .render_to_texture_async(
                                &device_handle.device,
                                &device_handle.queue,
                                &self.scene,
                                &surface.target_view,
                                &render_params,
                                self.debug,
                            ),
                    )
                    .expect("failed to render to texture");
                } else {
                    self.renderers[surface.dev_id]
                        .as_mut()
                        .unwrap()
                        .render_to_texture(
                            &device_handle.device,
                            &device_handle.queue,
                            &self.scene,
                            &surface.target_view,
                            &render_params,
                        )
                        .expect("failed to render to texture");
                }

                let surface_texture = surface
                    .surface
                    .get_current_texture()
                    .expect("failed to get surface texture");
                // Perform the copy
                // (TODO: Does it improve throughput to acquire the surface after the previous texture render has happened?)
                let mut encoder =
                    device_handle
                        .device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("Surface Blit"),
                        });
                surface.blitter.copy(
                    &device_handle.device,
                    &mut encoder,
                    &surface.target_view,
                    &surface_texture
                        .texture
                        .create_view(&wgpu::TextureViewDescriptor::default()),
                );
                device_handle.queue.submit([encoder.finish()]);
                surface_texture.present();

                {
                    device_handle.device.poll(wgpu::PollType::Poll).unwrap();
                }
                let new_time = Instant::now();
                self.stats.add_sample(stats::Sample {
                    frame_time_us: (new_time - self.frame_start_time).as_micros() as u64,
                });
                self.frame_start_time = new_time;
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, _event_loop: &winit::event_loop::ActiveEventLoop) {
        self.touch_state.end_frame();
        let touch_info = self.touch_state.info();
        if let Some(touch_info) = touch_info {
            let centre = Vec2::new(touch_info.zoom_centre.x, touch_info.zoom_centre.y);
            self.transform = Affine::translate(touch_info.translation_delta)
                * Affine::translate(centre)
                * Affine::scale(touch_info.zoom_delta)
                * Affine::rotate(touch_info.rotation_delta)
                * Affine::translate(-centre)
                * self.transform;
        }

        if let Some(render_state) = &mut self.state {
            render_state.window.request_redraw();
        }
    }

    fn user_event(&mut self, _event_loop: &winit::event_loop::ActiveEventLoop, event: UserEvent) {
        match event {
            #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
            UserEvent::HotReload => {
                let Some(render_state) = &mut self.state else {
                    return;
                };
                let device_handle = &self.context.devices[render_state.surface.dev_id];
                log::info!("==============\nReloading shaders");
                let start = Instant::now();
                let result = self.renderers[render_state.surface.dev_id]
                    .as_mut()
                    .unwrap()
                    .reload_shaders(&device_handle.device);
                // We know that the only async here (`pop_error_scope`) is actually sync, so blocking is fine
                match pollster::block_on(result) {
                    Ok(_) => log::info!("Reloading took {:?}", start.elapsed()),
                    Err(e) => log::error!("Failed to reload shaders: {e}"),
                }
            }
        }
    }

    fn suspended(&mut self, _event_loop: &winit::event_loop::ActiveEventLoop) {
        log::info!("Suspending");
        #[cfg(not(target_arch = "wasm32"))]
        // When we suspend, we need to remove the `wgpu` Surface
        if let Some(render_state) = self.state.take() {
            self.cached_window = Some(render_state.window);
        }
    }
}

fn run(
    event_loop: EventLoop<UserEvent>,
    args: Args,
    scenes: SceneSet,
    render_cx: RenderContext,
    #[cfg(target_arch = "wasm32")] render_state: RenderState,
) {
    use winit::keyboard::ModifiersState;

    #[cfg(not(target_arch = "wasm32"))]
    let (render_state, renderers) = (None::<RenderState>, vec![]);

    let cache_directory = get_cache_directory(&event_loop).unwrap();
    // The design of `RenderContext` forces delayed renderer initialisation to
    // not work on wasm, as WASM futures effectively must be 'static.
    // Otherwise, this could work by sending the result to event_loop.proxy
    // instead of blocking
    #[cfg(target_arch = "wasm32")]
    let (render_state, renderers) = {
        let mut renderers = vec![];
        renderers.resize_with(render_cx.devices.len(), || None);
        let id = render_state.surface.dev_id;
        let device_handle = &render_cx.devices[id];
        let cache: Option<(PipelineCache, PathBuf)> = if let Some(dir) = cache_directory.as_ref() {
            // Safety: Hoping for the best. Given that we're using as private a cache directory as possible, it's
            // probably fine?
            unsafe {
                load_pipeline_cache(
                    &device_handle.device,
                    &device_handle.adapter().get_info(),
                    dir,
                )
                .unwrap()
            }
        } else {
            None
        };
        let renderer = Renderer::new(
            &device_handle.device,
            RendererOptions {
                use_cpu: args.use_cpu,
                antialiasing_support: AA_CONFIGS.iter().copied().collect(),
                // We currently initialise on one thread on WASM, but mark this here
                // anyway
                num_init_threads: NonZeroUsize::new(1),
                pipeline_cache: cache.as_ref().map(|(cache, _)| cache.clone()),
            },
        )
        .map_err(|e| {
            // Pretty-print any renderer creation error using Display formatting before unwrapping.
            eprintln!("{e}");
            e
        })
        .expect("Failed to create renderer");
        #[cfg(feature = "wgpu-profiler")]
        let mut renderer = renderer;
        #[cfg(feature = "wgpu-profiler")]
        renderer
            .profiler
            .change_settings(wgpu_profiler::GpuProfilerSettings {
                enable_timer_queries: args.startup_gpu_profiling_on,
                enable_debug_groups: args.startup_gpu_profiling_on,
                ..Default::default()
            })
            .expect("Not setting max_num_pending_frames");
        renderers[id] = Some(renderer);
        if let Some((cache, file)) = cache {
            let result = write_pipeline_cache(&file, &cache);
            if let Err(e) = result {
                log::error!("Failed to write pipeline cache: {e}");
            }
        }
        (Some(render_state), renderers)
    };
    #[cfg(not(target_arch = "wasm32"))]
    let cache_data = if let Some(cache_directory) = cache_directory {
        let (tx, rx) = std::sync::mpsc::channel::<(PipelineCache, PathBuf)>();
        std::thread::spawn(move || {
            while let Ok((cache, path)) = rx.recv() {
                let result = write_pipeline_cache(&path, &cache);
                if let Err(e) = result {
                    log::error!("Failed to write pipeline cache: {e}");
                }
            }
        });
        Some((cache_directory, tx))
    } else {
        None
    };
    let debug = DebugLayers::none();

    let mut app = VelloApp {
        context: render_cx,
        renderers,
        state: render_state,
        #[cfg(not(target_arch = "wasm32"))]
        cached_window: None,
        #[cfg(not(target_arch = "wasm32"))]
        use_cpu: args.use_cpu,
        #[cfg(not(target_arch = "wasm32"))]
        num_init_threads: args.num_init_threads,
        scenes: scenes.scenes,
        scene: Scene::new(),
        fragment: Scene::new(),
        simple_text: SimpleText::new(),
        images: ImageCache::new(),
        stats: stats::Stats::new(),
        stats_shown: true,
        base_color: args.args.base_color,
        async_pipeline: args.async_pipeline,
        scene_complexity: None,
        complexity_shown: false,
        vsync_on: !args.startup_vsync_off,

        aa_config_ix: 0,

        frame_start_time: Instant::now(),
        start: Instant::now(),

        touch_state: multi_touch::TouchState::new(),
        navigation_fingers: HashSet::new(),
        transform: Affine::IDENTITY,
        mouse_down: false,
        prior_position: None,
        scene_ix: args.scene.unwrap_or(0),
        complexity: 0,
        prev_scene_ix: 0,
        modifiers: ModifiersState::default(),
        debug,
        #[cfg(not(target_arch = "wasm32"))]
        cache_data,
    };

    event_loop.run_app(&mut app).expect("run to completion");
}

fn window_attributes() -> WindowAttributes {
    Window::default_attributes()
        .with_inner_size(LogicalSize::new(1044, 800))
        .with_resizable(true)
        .with_title("Vello demo")
}

#[derive(Debug)]
enum UserEvent {
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    HotReload,
}

/// Entry point.
#[cfg(not(target_os = "android"))]
pub fn main() -> anyhow::Result<()> {
    // TODO: initializing both env_logger and console_logger fails on wasm.
    // Figure out a more principled approach.
    #[cfg(not(target_arch = "wasm32"))]
    env_logger::builder()
        .format_timestamp(Some(env_logger::TimestampPrecision::Millis))
        .filter_level(log::LevelFilter::Warn)
        .init();
    let scenes = args.args.select_scene_set()?;
    if let Some(scenes) = scenes {
        let event_loop = EventLoop::<UserEvent>::with_user_event().build()?;
        let render_cx = RenderContext::new();
        run(event_loop, args, scenes, render_cx);
    }
    Ok(())
}

mod minimal_pipeline_cache {
    // Copyright 2025 the Vello Authors
    // SPDX-License-Identifier: Apache-2.0 OR MIT

    //! Code related to managing wgpu pipeline caches, especially on Android

    use std::{
        io::ErrorKind,
        path::{Path, PathBuf},
    };

    use vello::wgpu::{self, AdapterInfo, Device, Features, PipelineCache};
    use winit::event_loop::EventLoop;

    pub(crate) fn get_cache_directory<T>(
        _event_loop: &EventLoop<T>,
    ) -> anyhow::Result<Option<PathBuf>> {
        #[expect(
            clippy::allow_attributes,
            reason = "Doesn't apply if a platform has a cache dir"
        )]
        #[allow(
            unreachable_code,
            reason = "Fallback path if none of the short-circuits apply"
        )]
        return Ok(None);
    }

    /// Load a pipeline cache for the given device, or create one if not present.
    ///
    /// # Safety
    ///
    /// The directory should only have been written into by [`write_pipeline_cache`].
    ///
    /// We recognise that this is an impossible standard, but that's because Vulkan
    /// makes UB unavoidable around invalid pipeline caches, so just do your best.
    pub(crate) unsafe fn load_pipeline_cache(
        device: &Device,
        adapter_info: &AdapterInfo,
        directory: &Path,
    ) -> anyhow::Result<Option<(PipelineCache, PathBuf)>> {
        if !device.features().contains(Features::PIPELINE_CACHE) {
            return Ok(None);
        }
        let cache_key = wgpu::util::pipeline_cache_key(adapter_info).ok_or_else(|| {
        anyhow::anyhow!(
            "Adapter info indicates that pipeline cache is not supported, but device has feature."
        )
    })?;
        let cache_file = directory.join(cache_key);
        let data = match std::fs::read(&cache_file) {
            Ok(data) => {
                log::info!("Successfully loaded pipeline cache");
                Some(data)
            }
            Err(e) if e.kind() == ErrorKind::NotFound => None,
            Err(e) => return Err(e.into()),
        };
        let cache = unsafe {
            // Safety: Met by the fact that `write_pipeline_cache` wrote only the data from
            // PipelineCache::get_data.
            device.create_pipeline_cache(&wgpu::PipelineCacheDescriptor {
                label: Some("with_winit.pipeline_cache"),
                data: data.as_deref(),
                fallback: true,
            })
        };
        Ok(Some((cache, cache_file)))
    }

    pub(crate) fn write_pipeline_cache(path: &Path, cache: &PipelineCache) -> anyhow::Result<()> {
        let Some(data) = cache.get_data() else {
            return Ok(());
        };
        let new_path = path.with_extension(".new");
        let () = std::fs::write(&new_path, data)?;
        if let Err(e) = std::fs::rename(&new_path, path) {
            let () = std::fs::remove_file(&new_path)?;
            // Return the failure from renaming
            Err(e.into())
        } else {
            Ok(())
        }
    }
}
