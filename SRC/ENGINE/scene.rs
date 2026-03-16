#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Scen {
    mvie: Mvie,
}

impl Scen {
    pub fn pmvie(&self) -> &Mvie {
        &self.mvie
    }
}
