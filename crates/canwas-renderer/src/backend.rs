//! The render backend trait and built-in test backends.

use canwas_core::viewport::Viewport;

use crate::command::RenderCommand;

/// A backend that can execute render commands.
///
/// Implement this trait to add a new rendering target (Canvas 2D, WebGL,
/// WebGPU, terminal, etc.).
///
/// ## Lifecycle
///
/// ```text
/// begin_frame(viewport) → execute(commands) → end_frame()
/// ```
///
/// The pipeline calls these once per frame. `begin_frame` receives the
/// viewport so the backend can set up the world→screen coordinate transform.
/// `execute` processes the command buffer (world-space coordinates).
/// `end_frame` finalizes (e.g. presents the frame, flushes batches).
pub trait RenderBackend {
    type Error: std::error::Error;

    fn begin_frame(&mut self, viewport: &Viewport) -> Result<(), Self::Error>;
    fn execute(&mut self, commands: &[RenderCommand]) -> Result<(), Self::Error>;
    fn end_frame(&mut self) -> Result<(), Self::Error>;

    fn name(&self) -> &str;
}

/// No-op backend for benchmarking the pipeline without rendering overhead.
#[derive(Debug, Default)]
pub struct NullBackend {
    pub frame_count: u64,
    pub command_count: u64,
}

impl RenderBackend for NullBackend {
    type Error = std::convert::Infallible;

    fn begin_frame(&mut self, _viewport: &Viewport) -> Result<(), Self::Error> {
        self.frame_count += 1;
        Ok(())
    }

    fn execute(&mut self, commands: &[RenderCommand]) -> Result<(), Self::Error> {
        self.command_count += commands.len() as u64;
        Ok(())
    }

    fn end_frame(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }

    fn name(&self) -> &str {
        "null"
    }
}

/// Recording backend that captures commands for assertion in tests.
#[derive(Debug, Default)]
pub struct RecordingBackend {
    pub frames: Vec<Vec<RenderCommand>>,
    current_frame: Vec<RenderCommand>,
}

impl RecordingBackend {
    pub fn last_frame(&self) -> Option<&[RenderCommand]> {
        self.frames.last().map(|f| f.as_slice())
    }

    pub fn total_commands(&self) -> usize {
        self.frames.iter().map(|f| f.len()).sum()
    }
}

impl RenderBackend for RecordingBackend {
    type Error = std::convert::Infallible;

    fn begin_frame(&mut self, _viewport: &Viewport) -> Result<(), Self::Error> {
        self.current_frame.clear();
        Ok(())
    }

    fn execute(&mut self, commands: &[RenderCommand]) -> Result<(), Self::Error> {
        self.current_frame.extend_from_slice(commands);
        Ok(())
    }

    fn end_frame(&mut self) -> Result<(), Self::Error> {
        self.frames.push(std::mem::take(&mut self.current_frame));
        Ok(())
    }

    fn name(&self) -> &str {
        "recording"
    }
}
