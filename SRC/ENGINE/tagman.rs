use std::cell::RefCell;
use std::rc::Rc;

pub type Ctg = i32;
pub type Cno = i32;

// Match C++ ksidInvalid
pub const KSID_INVALID: i32 = -1;

#[derive(Debug)]
pub struct Crf; // Placeholder for class CRF; PCRF = *mut CRF

/// Full TAG structure from INC/TAGMAN.H:
/// struct TAG {
///     long sid;     // Source ID (or ksidUseCrf)
///     PCRF pcrf;    // File to look in for this chunk if sid is ksidUseCrf
///     CTG ctg;      // CTG of chunk
///     CNO cno;      // CNO of chunk
/// };
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Tag {
    pub sid: i32,                      // Source ID (or ksidUseCrf)
    #[serde(skip_serializing, skip_deserializing)]
    pub pcrf: Option<Rc<RefCell<Crf>>>, // File reference (None if not ksidUseCrf)
    pub ctg: Ctg,                      // Chunk Type Group
    pub cno: Cno,                      // Chunk Number
}

impl Tag {
    /// Create a new invalid TAG (sid = ksidInvalid).
    pub fn invalid() -> Self {
        Self {
            sid: KSID_INVALID,
            pcrf: None,
            ctg: 0,
            cno: 0,
        }
    }
}