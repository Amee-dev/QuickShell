//! One on-demand Win32 window. No OpenGL context or GPU driver in the tray.
mod paint;
use crate::ui::Launcher;
use egui::{Context, ViewportCommand, ViewportId};
use std::time::Instant;
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalSize, PhysicalPosition},
    error::EventLoopError,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    platform::run_on_demand::EventLoopExtRunOnDemand,
    window::{Icon, Window, WindowId},
};

pub struct Desktop(EventLoop<Instant>);
impl Desktop {
    pub fn new() -> Result<Self, EventLoopError> {
        Ok(Self(EventLoop::<Instant>::with_user_event().build()?))
    }
    pub fn show(&mut self, app: &mut Launcher) -> Result<(), Box<dyn std::error::Error>> {
        let ctx = Context::default();
        let proxy = self.0.create_proxy();
        ctx.set_request_repaint_callback(move |info| {
            if let Some(time) = Instant::now().checked_add(info.delay) {
                let _ = proxy.send_event(time);
            }
        });
        let mut session = Session {
            app,
            ctx,
            view: None,
            deadline: None,
            error: None,
        };
        self.0.run_app_on_demand(&mut session)?;
        if let Some(err) = session.error {
            return Err(err.into());
        }
        Ok(())
    }
}

struct Session<'a> {
    app: &'a mut Launcher,
    ctx: Context,
    view: Option<(Window, egui_winit::State, paint::Canvas)>,
    deadline: Option<Instant>,
    error: Option<winit::error::OsError>,
}
impl ApplicationHandler<Instant> for Session<'_> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.view.is_some() {
            return;
        }
        let size = self.app.theme.size(true, 0);
        let icon = Icon::from_rgba(
            include_bytes!(concat!(env!("OUT_DIR"), "/icon.rgba")).to_vec(),
            64,
            64,
        )
        .ok();
        let attrs = Window::default_attributes()
            .with_title("QuickShell")
            .with_visible(false)
            .with_decorations(false)
            .with_resizable(false)
            .with_window_icon(icon)
            .with_inner_size(LogicalSize::new(size.x, size.y));
        let win = match event_loop.create_window(attrs) {
            Ok(win) => win,
            Err(e) => {
                self.error = Some(e);
                event_loop.exit();
                return;
            }
        };
        if let Some(monitor) = win.current_monitor() {
            let pos = monitor.position();
            let screen = monitor.size();
            let client = win.outer_size();
            win.set_outer_position(PhysicalPosition::new(
                pos.x + screen.width.saturating_sub(client.width) as i32 / 2,
                pos.y + screen.height.saturating_sub(client.height) as i32 / 3,
            ));
        }
        let input = egui_winit::State::new(
            self.ctx.clone(),
            ViewportId::ROOT,
            &win,
            Some(win.scale_factor() as f32),
            None,
            Some(4096),
        );
        self.app.attach(&self.ctx, &win);
        win.set_visible(true);
        win.focus_window();
        win.request_redraw();
        self.view = Some((win, input, paint::Canvas::default()));
    }
    fn user_event(&mut self, _: &ActiveEventLoop, time: Instant) {
        self.deadline = Some(time.min(self.deadline.unwrap_or(time)));
    }
    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if let Some(t) = self.deadline {
            if t > Instant::now() {
                el.set_control_flow(ControlFlow::WaitUntil(t));
                return;
            }
            self.deadline = None;
            if let Some((win, ..)) = &self.view {
                win.request_redraw();
            }
        }
        el.set_control_flow(ControlFlow::Wait);
    }
    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some((win, state, canvas)) = &mut self.view else {
            return;
        };
        if id != win.id() {
            return;
        }
        if matches!(event, WindowEvent::CloseRequested) {
            el.exit();
            return;
        }
        // RedrawRequested already *is* the requested paint. Feeding its
        // repaint hint back to winit would schedule another frame forever.
        if !matches!(event, WindowEvent::RedrawRequested) {
            if state.on_window_event(win, &event).repaint {
                win.request_redraw();
            }
            return;
        }
        let mut input = state.take_egui_input(win);
        egui_winit::update_viewport_info(
            input.viewports.entry(ViewportId::ROOT).or_default(),
            &self.ctx,
            win,
            false,
        );
        let out = self.ctx.run(input, |ctx| self.app.update(ctx));
        state.handle_platform_output(win, out.platform_output);
        if let Some(v) = out.viewport_output.get(&ViewportId::ROOT) {
            for command in &v.commands {
                match command {
                    ViewportCommand::Close => {
                        el.exit();
                        return;
                    }
                    ViewportCommand::InnerSize(size) => {
                        let _ = win.request_inner_size(LogicalSize::new(
                            size.x * out.pixels_per_point / win.scale_factor() as f32,
                            size.y * out.pixels_per_point / win.scale_factor() as f32,
                        ));
                    }
                    ViewportCommand::StartDrag => {
                        let _ = win.drag_window();
                    }
                    ViewportCommand::Minimized(m) => win.set_minimized(*m),
                    _ => {}
                }
            }
        }
        let meshes = self.ctx.tessellate(out.shapes, out.pixels_per_point);
        canvas.draw(
            win,
            out.pixels_per_point,
            meshes,
            out.textures_delta,
            self.app.glass_frame,
        );
    }
}
