use anyhow::Result;
use std::num::NonZeroUsize;
use std::sync::Arc;
use vello::util::{RenderContext, RenderSurface};
use vello::{AaConfig, RenderParams, Renderer, RendererOptions, Scene};
use vello::wgpu; // Re-export from vello to ensure version matching
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowId};

// Holds the GPU context and the renderers for different surfaces
struct VelloApp {
    context: RenderContext,
    renderers: Vec<Option<Renderer>>,
    state: Option<RenderState>,
}

// Holds the state for a specific window
struct RenderState {
    window: Arc<Window>,
    surface: RenderSurface<'static>,
}

impl ApplicationHandler for VelloApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        // 1. Create the Window
        let window_attributes = Window::default_attributes()
            .with_title("Simple Vello Window")
            .with_inner_size(winit::dpi::LogicalSize::new(800.0, 600.0));
        
        let window = Arc::new(event_loop.create_window(window_attributes).unwrap());

        // 2. Create the Surface (integrates winit window with wgpu)
        let size = window.inner_size();
        let surface_future = self.context.create_surface(
            window.clone(),
            size.width,
            size.height,
            wgpu::PresentMode::AutoVsync,
        );
        // We block here because wgpu surface creation is async, but resumed is sync
        let surface = pollster::block_on(surface_future).expect("Error creating surface");

        // 3. Create the Renderer
        // We need a renderer specifically for the device this surface belongs to.
        // We resize the list of renderers to match the number of devices (GPUs) found.
        self.renderers.resize_with(self.context.devices.len(), || None);
        
        let dev_id = surface.dev_id;
        self.renderers[dev_id].get_or_insert_with(|| {
            Renderer::new(
                &self.context.devices[dev_id].device,
                RendererOptions {
                    surface_format: Some(surface.format),
                    use_cpu: false,
                    antialiasing_support: vec![AaConfig::Area],
                    num_init_threads: NonZeroUsize::new(1),
                },
            )
            .expect("Failed to create renderer")
        });

        // Store the state so we can access it in window_event
        self.state = Some(RenderState { window, surface });
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        // Ensure the event is for our window
        let Some(render_state) = &mut self.state else { return };
        if render_state.window.id() != window_id { return; }

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if size.width > 0 && size.height > 0 {
                    self.context.resize_surface(
                        &mut render_state.surface,
                        size.width,
                        size.height,
                    );
                    render_state.window.request_redraw();
                }
            }
            WindowEvent::RedrawRequested => {
                let width = render_state.surface.config.width;
                let height = render_state.surface.config.height;
                let device_handle = &self.context.devices[render_state.surface.dev_id];

                // 1. Prepare the Scene
                // An empty scene will just render the base color (background)
                let scene = Scene::new();

                // 2. Prepare Render Parameters
                let render_params = RenderParams {
                    base_color: vello::peniko::Color::WHITE, // The "blank screen" color
                    width,
                    height,
                    antialiasing_method: AaConfig::Area,
                };

                // 3. Render to Texture
                let renderer = self.renderers[render_state.surface.dev_id]
                    .as_mut()
                    .expect("Renderer should exist");

                // Render the scene into an internal texture provided by the surface
                renderer
                    .render_to_surface(
                        &device_handle.device,
                        &device_handle.queue,
                        &scene,
                        &render_state.surface.target_view,
                        &render_params,
                    )
                    .expect("Failed to render to surface");

                // 4. Present
                let surface_texture = render_state
                    .surface
                    .surface
                    .get_current_texture()
                    .expect("Failed to get surface texture");

                // Copy the rendered result to the actual window surface
                // (Vello renders to an intermediate texture for performance/compatibility)
                let mut encoder = device_handle.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("Surface Blit"),
                });

                render_state.surface.blitter.copy(
                    &device_handle.device,
                    &mut encoder,
                    &render_state.surface.target_view,
                    &surface_texture
                        .texture
                        .create_view(&wgpu::TextureViewDescriptor::default()),
                );

                device_handle.queue.submit([encoder.finish()]);
                surface_texture.present();
            }
            _ => {}
        }
    }
}

fn main() -> Result<()> {
    let event_loop = EventLoop::new()?;
    event_loop.set_control_flow(ControlFlow::Wait);

    let mut app = VelloApp {
        context: RenderContext::new(),
        renderers: vec![],
        state: None,
    };

    app.run_app(&mut event_loop)?;
    Ok(())
}
