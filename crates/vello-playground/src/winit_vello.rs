use std::sync::Arc;

use anyhow::Result;
use vello::{
    peniko::color::palette,
    util::{RenderContext, RenderSurface},
    wgpu::{self, CurrentSurfaceTexture},
    {AaConfig, Renderer, RendererOptions, Scene},
};
use winit::{
    application::ApplicationHandler,
    dpi::LogicalSize,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoop},
    window::{Window, WindowAttributes},
};

pub fn main<D: Drawer>(drawer: D) -> Result<()> {
    let event_loop = EventLoop::new()?;
    let mut app = App::new(drawer);
    event_loop.run_app(&mut app)?;
    Ok(())
}

struct App<D> {
    render_context: RenderContext,
    renderers: Vec<Option<Renderer>>,
    render_state: Option<RenderState>,
    scene: Scene,
    drawer: D,
    // start_time: Instant,
}

struct RenderState {
    window: Arc<Window>,
    surface: RenderSurface<'static>,
    valid_surface: bool,
}

#[derive(Clone, Copy)]
pub struct Canvas {
    pub width: u32,
    pub height: u32,
    // elapsed_seconds: f64,
}

pub trait Drawer {
    fn draw_scene(&mut self, scene: &mut Scene, canvas: Canvas);
}

impl<D: Drawer> App<D> {
    fn new(drawer: D) -> Self {
        Self {
            render_context: RenderContext::new(),
            renderers: Vec::new(),
            render_state: None,
            scene: Scene::new(),
            drawer,
            // start_time: Instant::now(),
        }
    }

    fn renderer_for_surface(&mut self, surface: &RenderSurface<'_>) -> &mut Renderer {
        self.renderers
            .resize_with(self.render_context.devices.len(), || None);

        self.renderers[surface.dev_id].get_or_insert_with(|| {
            let device = &self.render_context.devices[surface.dev_id].device;
            Renderer::new(device, RendererOptions::default()).expect("failed to create renderer")
        })
    }
}

impl<D: Drawer> ApplicationHandler for App<D> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.render_state.is_some() {
            return;
        }

        let window = Arc::new(
            event_loop
                .create_window(window_attributes())
                .expect("failed to create window"),
        );
        let size = window.inner_size();
        let surface = pollster::block_on(self.render_context.create_surface(
            window.clone(),
            size.width,
            size.height,
            wgpu::PresentMode::AutoVsync,
        ))
        .expect("failed to create render surface");

        self.renderer_for_surface(&surface);
        self.render_state = Some(RenderState {
            window,
            surface,
            valid_surface: true,
        });
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: winit::window::WindowId,
        event: WindowEvent,
    ) {
        let Some(render_state) = &mut self.render_state else {
            return;
        };
        if render_state.window.id() != window_id {
            return;
        }

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if size.width == 0 || size.height == 0 {
                    render_state.valid_surface = false;
                    return;
                }

                self.render_context.resize_surface(
                    &mut render_state.surface,
                    size.width,
                    size.height,
                );
                render_state.valid_surface = true;
                render_state.window.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                self.render_frame();
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(render_state) = &self.render_state {
            render_state.window.request_redraw();
        }
    }
}

impl<D: Drawer> App<D> {
    fn render_frame(&mut self) {
        let Some(render_state) = &mut self.render_state else {
            return;
        };
        if !render_state.valid_surface {
            return;
        }

        let width = render_state.surface.config.width;
        let height = render_state.surface.config.height;

        self.scene.reset();
        self.drawer.draw_scene(
            &mut self.scene,
            Canvas {
                width,
                height,
                // elapsed_seconds: self.start_time.elapsed().as_secs_f64(),
            },
        );

        let device_id = render_state.surface.dev_id;
        let device_handle = &self.render_context.devices[device_id];
        self.renderers[device_id]
            .as_mut()
            .expect("renderer was initialized in resumed")
            .render_to_texture(
                &device_handle.device,
                &device_handle.queue,
                &self.scene,
                &render_state.surface.target_view,
                &vello::RenderParams {
                    base_color: palette::css::WHITE,
                    width,
                    height,
                    antialiasing_method: AaConfig::Area,
                },
            )
            .expect("failed to render scene");

        let surface_texture = match render_state.surface.surface.get_current_texture() {
            CurrentSurfaceTexture::Success(surface_texture) => surface_texture,
            CurrentSurfaceTexture::Outdated | CurrentSurfaceTexture::Suboptimal(_) => {
                self.render_context.configure_surface(&render_state.surface);
                render_state.window.request_redraw();
                return;
            }
            CurrentSurfaceTexture::Occluded | CurrentSurfaceTexture::Timeout => {
                render_state.window.request_redraw();
                return;
            }
            CurrentSurfaceTexture::Lost => panic!("surface was lost"),
            CurrentSurfaceTexture::Validation => panic!("validation error getting surface"),
        };

        let mut encoder =
            device_handle
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("minimal_winit surface blit"),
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
        device_handle.device.poll(wgpu::PollType::Poll).unwrap();
    }
}

fn window_attributes() -> WindowAttributes {
    Window::default_attributes()
        .with_title("Minimal Vello + winit")
        .with_inner_size(LogicalSize::new(900.0, 600.0))
        .with_resizable(true)
}

// fn draw_scene(scene: &mut Scene, canvas: Canvas) {
//     // Here you can write your drawing logic.
//     //
//     // Vello records drawing commands into `scene`. Later, `Renderer::render_to_texture`
//     // turns those commands into pixels on the GPU.
//
//     let margin = 40.0;
//     let width = canvas.width as f64;
//     let height = canvas.height as f64;
//
//     let background_panel = RoundedRect::new(margin, margin, width - margin, height - margin, 12.0);
//     scene.fill(
//         Fill::NonZero,
//         Affine::IDENTITY,
//         Color::from_rgb8(245, 247, 250),
//         None,
//         &background_panel,
//     );
//
//     let outline = Stroke::new(4.0);
//     scene.stroke(
//         &outline,
//         Affine::IDENTITY,
//         Color::from_rgb8(42, 62, 87),
//         None,
//         &background_panel,
//     );
//
//     let circle_x = width * 0.5 + canvas.elapsed_seconds.sin() * 120.0;
//     let circle = Circle::new((circle_x, height * 0.45), 70.0);
//     scene.fill(
//         Fill::NonZero,
//         Affine::IDENTITY,
//         Color::from_rgb8(52, 152, 219),
//         None,
//         &circle,
//     );
//
//     let label_bar = Rect::new(
//         margin + 30.0,
//         height - 130.0,
//         width - margin - 30.0,
//         height - 95.0,
//     );
//     scene.fill(
//         Fill::NonZero,
//         Affine::IDENTITY,
//         Color::from_rgb8(231, 76, 60),
//         None,
//         &label_bar,
//     );
//
//     let diagonal = Line::new(
//         (margin + 30.0, margin + 30.0),
//         (width - margin - 30.0, height - 150.0),
//     );
//     scene.stroke(
//         &Stroke::new(2.0),
//         Affine::IDENTITY,
//         Color::from_rgb8(39, 174, 96),
//         None,
//         &diagonal,
//     );
// }
