#[cfg(gryt_voice_linked)]
mod linked;
#[cfg(gryt_voice_linked)]
pub use linked::Engine;
#[cfg(all(gryt_voice_linked, feature = "tone"))]
pub mod tone;

#[cfg(not(gryt_voice_linked))]
pub struct Engine;

#[cfg(not(gryt_voice_linked))]
impl Engine {
    pub fn new(_on_line: impl FnMut(&str) + Send + 'static) -> Option<Self> {
        None
    }

    pub fn command(&self, _line: &str) {}
}
