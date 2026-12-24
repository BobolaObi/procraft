//! The session in a window its caller owns and draws (the desktop app): the caller makes the
//! device and the surface, draws each frame and presents it.

use std::time::{Duration, Instant};

use procraft_engine::profile::Profile;
use procraft_gpu::{Gpu, wgpu};

use crate::CanvasSession;

impl CanvasSession {
    /// Paints with `gpu` (made for the caller's surface): the canvas is made on it now.
    pub fn use_gpu(&self, gpu: Gpu) {
        self.shared.lock().gpu.get_or_insert(gpu);
        self.shared.make_canvas();
    }

    /// The window is `width` × `height` pixels: the canvas is placed in it the first time.
    pub fn show_in(&self, width: u32, height: u32) {
        let mut st = self.shared.lock();
        st.window_size = (width.max(1), height.max(1));
        st.place_view();
        st.needs_frame = true;
        // the brush studio's pad: its canvas as big as the window
        let told = self.pad_follows_window(&mut st);
        drop(st);
        if told {
            self.tell_plugins(crate::plugin_run::Hook::StrokeKept);
        }
    }

    /// Draws a frame into `view` (`format`, `size` window pixels, its colours shown in `screen`),
    /// which the caller then presents. `started` is when drawing began. How soon another frame is
    /// wanted, if one is: at once while the view settles or caches are remade, later while the
    /// selection's bands drift (when they have moved a pixel).
    pub fn draw(
        &self,
        view: &wgpu::TextureView,
        format: wgpu::TextureFormat,
        size: (u32, u32),
        screen: Profile,
        started: Instant,
    ) -> Option<Duration> {
        let began = Instant::now();
        let mut st = self.shared.lock();
        let held = Instant::now();
        // being redrawn a stroke at a time: the picture as it was until that is done
        if st.holding_frames {
            return None;
        }
        // the pen input that came while the canvas was held goes in this frame, as do the frosted
        // panels told meanwhile
        self.shared.take_queued_input(&mut st);
        self.shared.take_glass(&mut st);
        // (the stroke's lag: this frame shows what the stroke took in, once the caller presents it;
        // see `stroke_lag.rs`)
        self.shared.stroke_lag.lock().gathered(Instant::now());
        let waited = procraft_gpu::gpu_waited_here();
        // (what it sends waits for none of the GPU's work before it with the canvas held: below)
        let waits_for_none = procraft_gpu::waits_for_none();
        st.draw_frame(view, format, size, screen, started);
        drop(waits_for_none);
        let sent_to = st.gpu.clone();
        let waited = procraft_gpu::gpu_waited_here().saturating_sub(waited);
        // (when it shows on the screen isn't told here: see `stroke_lag.rs`)
        let ended = {
            let mut lag = self.shared.stroke_lag.lock();
            lag.drawn(st.canvas.as_deref());
            // (the caller hands it over)
            lag.frame_took(held.elapsed(), None);
            lag.shown(Instant::now(), waited, None)
        };
        self.shared.tell_strokes(ended, &mut st);
        self.shared.lands_on.note(&st);
        // (for a slow frame's line: see `CanvasSession::slow_frame_note`)
        self.shared.frame_notes.note(&st);
        let took = began.elapsed();
        crate::activity::Counts::add(&self.shared.counts.frames);
        // what the frame laid (a stroke committed) may be new to save
        self.shared.nudge.nudge();
        // (the history being packed: a frame then takes in what is done, as this loop draws only
        // frames)
        let next = if st.needs_frame {
            Some(Duration::ZERO)
        } else {
            st.frame_due.into_iter().chain(st.pack_look).min().map(|at| at.saturating_duration_since(Instant::now()))
        };
        drop(st);
        // a GPU far behind what frames send it is let catch up here, nothing held
        if let Some(gpu) = sent_to {
            gpu.queue.within_most();
        }
        // with the canvas let go (the system may take its time: see `FrameNotes::look`): the app's
        // memory looked at where that is due, and the frame among the run's worst moments, if it
        // is one (see `worst.rs`)
        self.shared.frame_notes.look();
        crate::worst::offer(took, "a canvas frame", || self.shared.frame_notes.about());
        next
    }

    /// Something changed since the last frame was drawn.
    pub fn wants_frame(&self) -> bool {
        self.shared.input_waiting() || self.shared.glass_waiting() || self.shared.lock().needs_frame
    }

    /// Draws the whole canvas fitted and centred on black into `view` (a second display's
    /// window, `format`, `size` pixels, its colours shown in `screen`): Project canvas.
    pub fn draw_projection(
        &self,
        view: &wgpu::TextureView,
        format: wgpu::TextureFormat,
        size: (u32, u32),
        screen: Profile,
    ) {
        self.shared.lock().draw_fitted(view, format, size, screen);
    }

    /// How many frames of the canvas have been drawn: a second display showing it is drawn again
    /// when this changes.
    pub fn frames_drawn(&self) -> u64 {
        self.shared.lock().frames
    }
}
