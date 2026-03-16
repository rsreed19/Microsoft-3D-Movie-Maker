#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Body;

impl Body {
    pub fn set_bwld(&mut self, _bwld: &Bwld) {}
}