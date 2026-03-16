#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Tmpl;

impl Tmpl {
    pub fn pbody_create(&self) -> Option<Rc<RefCell<Body>>> {
        Some(Rc::new(RefCell::new(Body::default())))
    }

    pub fn f_set_default_cost(&self, _body: &mut Body) {}
}
