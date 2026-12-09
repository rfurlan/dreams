//! Headless WGPU frame graph for the Dreams renderer port.

pub mod renderer;
pub mod scene;

pub use renderer::{Image, RenderSettings, render_loaded, render_scene};
pub use scene::{Camera, LoadedScene, Scene, Scene as RenderScene};
