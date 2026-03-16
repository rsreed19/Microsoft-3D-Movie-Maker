#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Mvie {
    bwld: Bwld,
}

impl Mvie {
    pub fn pbwld(&self) -> &Bwld {
        &self.bwld
    }
}