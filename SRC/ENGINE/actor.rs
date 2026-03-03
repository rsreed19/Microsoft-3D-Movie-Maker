//! Minimal, idiomatic Rust translation of the C++ `ACTR` constructor.
//!
//! This file defines `Actor` and a simple `new()` constructor that mirrors
//! the C++ initialization semantics (sentinel constants and option-wrapped
//! tags). Additional fields and behavior can be expanded incrementally.

pub const ARID_NIL: i32 = -1;
pub const KSID_INVALID: i32 = -1;
pub const KLW_MAX: i32 = 0x7FFFFFFF;
pub const KLW_MIN: i32 = -KLW_MAX;
pub const KNFRM_INVALID: i32 = KLW_MAX;

/// Minimal placeholder types to model C++ pointers used in `ACTR`.
use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::io::Write;

// compression utilities for binary serialization
use flate2::{write::GzEncoder, read::GzDecoder, Compression};

// no direct import needed for bincode functions

// From kauai/SRC/CHUNK.H and CRF.H
pub type Ctg = u32; // chunk tag/type (typedef ulong)
pub type Cno = u32; // chunk number (typedef ulong)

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

/// XYZ — a point in 3D space along an actor's route.
/// From INC/ACTOR.H: struct XYZ.
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Xyz {
    pub dxr: f32,  // delta x (Brender scalar)
    pub dyr: f32,  // delta y
    pub dzr: f32,  // delta z
}

impl Xyz {
    pub fn new(dxr: f32, dyr: f32, dzr: f32) -> Self {
        Self { dxr, dyr, dzr }
    }

    pub fn zero() -> Self {
        Self { dxr: 0.0, dyr: 0.0, dzr: 0.0 }
    }
}

/// Route Point (RPT) — a node plus distance to next node on a route.
/// From INC/ACTOR.H: struct RPT.
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct Rpt {
    pub xyz: Xyz,              // Point in 3D space
    pub dwr: f32,              // Distance from this node to next (Brender scalar)
}

impl Rpt {
    pub fn new(xyz: Xyz, dwr: f32) -> Self {
        Self { xyz, dwr }
    }
}

/// Route TErminal Location (RTEL) — a function of space and time on a route.
/// From INC/ACTOR.H: struct RTEL.
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Rtel {
    pub irpt: i32,            // The preceding node for the given point
    pub dwr_offset: f32,      // Absolute linear distance beyond node irpt
    pub dnfrm: i32,           // Delta frame number (time) at this point
}

impl Rtel {
    pub fn new(irpt: i32, dwr_offset: f32, dnfrm: i32) -> Self {
        Self { irpt, dwr_offset, dnfrm }
    }
}

/// Actor Event (AEV) — fixed part of an event record in the GG.
/// From INC/ACTOR.H: struct AEV.
/// Variable data follows this in the GG.
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct Aev {
    pub aet: i32,       // Actor Event Type
    pub nfrm: i32,      // Absolute frame number
    pub rtel: Rtel,     // Route location for this event
}

/// Sound Motion Match (SMM) — aev + sound data grouped in a GL.
/// From INC/ACTOR.H: struct SMM.
/// Not to be saved with a movie.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Smm {
    pub aev: Aev,
    // aevsnd data would follow
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Bmat34 {
    // br_matrix34 is a 3x4 transformation matrix from Brender.
    // For now, keep as an opaque wrapper.
    // In production, could use nalgebra::Matrix3x4 or similar,
    // or bind to Brender's br_matrix34 via FFI.
    _data: [f32; 12],
}

impl Bmat34 {
    /// Create an identity matrix (no rotation/scale, zero translation).
    pub fn identity() -> Self {
        Self {
            _data: [
                1.0, 0.0, 0.0, 0.0,  // row 0: 1 0 0 | 0
                0.0, 1.0, 0.0, 0.0,  // row 1: 0 1 0 | 0
                0.0, 0.0, 1.0, 0.0,  // row 2: 0 0 1 | 0
            ],
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AevPull {
    // Squash/stretch transform scalars (from INC/ACTOR.H: struct AEVPULL)
    pub r_scale_x: f32,
    pub r_scale_y: f32,
    pub r_scale_z: f32,
}

impl Default for AevPull {
    fn default() -> Self {
        Self {
            r_scale_x: 1.0,
            r_scale_y: 1.0,
            r_scale_z: 1.0,
        }
    }
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Xfrm {
    // Transformation state for actor (from INC/ACTOR.H: struct XFRM)
    pub bmat34_fwd: Bmat34,     // Rotation fwd: path rotation post applied
    pub aevpull: AevPull,       // Stretching (pulling) constants
    pub r_scale_step: f32,      // Uniform scaling to be applied to step size
    pub bmat34_cur: Bmat34,     // Path independent single frame & static rotation
    pub xa_path: f32,            // Path portion of rotation (x angle)
    pub ya_path: f32,            // Path portion of rotation (y angle)
    pub za_path: f32,            // Path portion of rotation (z angle)
}

/// General Group (GG) — a C++ container for variable-size records.
/// PGG = *mut GG (raw pointer in C++).
///
/// In the Actor, _pggaev stores actor events (AEV records + variable data).
/// For Rust we give it a concrete structure holding a `Vec<Aev>`.
/// This lets us perform real operations instead of just simulating.
#[derive(Debug)]
pub struct Gg {
    pub events: Vec<Aev>,
}

impl Gg {
    pub fn new() -> Self {
        Self { events: Vec::new() }
    }
}

/// General List (GL) — a C++ container for arrays of fixed-size elements.
/// PGL = *mut GL (raw pointer in C++).
///
/// In the Actor:
/// - _pglrpt: route points (RPT array)
/// - _pglsmm: sound motion match entries (SMM array)
///
/// We implement a generic Rust wrapper with a Vec<T> so we actually
/// store elements and can manipulate them.
#[derive(Debug)]
pub struct Gl<T> {
    pub items: Vec<T>,
}

impl<T> Gl<T> {
    pub fn new() -> Self {
        Self { items: Vec::new() }
    }
}

/// Actor Template — contains body & action list for an actor.
/// TMPL *_ptmpl in C++ (raw pointer).
/// For Rust, wrap in Rc<RefCell<Tmpl>> for shared mutable ownership.
#[derive(Debug)]
pub struct Tmpl;

/// Actor Body — visual representation and animation state.
/// BODY *_pbody in C++ (raw pointer).
/// For Rust, wrap in Rc<RefCell<Body>> for shared mutable ownership.
#[derive(Debug)]
pub struct Body;

/// Scene — container for actors and other elements in a movie scene.
/// SCEN *_pscen in C++ (raw pointer).
///
/// In Rust we maintain a list of strong references to actors so the scene
/// owns them, while each actor holds a weak back-pointer to avoid cycles.
#[derive(Debug, Default)]
pub struct Scen {
    /// Optional human-readable scene name.
    pub name: String,
    /// When the scene was created or saved (seconds since UNIX epoch).
    pub timestamp: Option<u64>,
    actors: Vec<Rc<RefCell<Actor>>>,
}

impl Scen {
    pub fn new() -> Self {
        Self { name: String::new(), timestamp: None, actors: Vec::new() }
    }

    /// Return an iterator over the actors (strong `Rc` clones).
    pub fn iter(&self) -> impl Iterator<Item = Rc<RefCell<Actor>>> + '_ {
        self.actors.iter().cloned()
    }

    /// Return mutable iterator over the actors (mutable borrow of each).
    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut Rc<RefCell<Actor>>> {
        self.actors.iter_mut()
    }

    /// Iterate over actor IDs (copying the integers).
    pub fn iter_ids(&self) -> impl Iterator<Item = i32> + '_ {
        self.actors.iter().map(|a| a.borrow().arid)
    }

    /// Iterate only over actors currently on stage.
    pub fn iter_on_stage(&self) -> impl Iterator<Item = Rc<RefCell<Actor>>> + '_ {
        self.actors
            .iter()
            .filter(|a| a.borrow().is_on_stage())
            .cloned()
    }

    /// Mutable iterator for actors on stage (allows mutation of the Rc pointers).
    pub fn iter_mut_on_stage(&mut self) -> impl Iterator<Item = &mut Rc<RefCell<Actor>>> {
        self.actors.iter_mut().filter(|a| a.borrow().is_on_stage())
    }

    /// Set the scene's human-readable name. Useful for UI labels.
    pub fn set_name(&mut self, name: impl Into<String>) {
        self.name = name.into();
    }

    /// Clear any name previously assigned.
    pub fn clear_name(&mut self) {
        self.name.clear();
    }

    /// Get the scene name (may be empty).
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Update the timestamp to the current system time.
    pub fn update_timestamp(&mut self) {
        self.timestamp = Some(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0),
        );
    }

    /// Clear both name and timestamp metadata.
    pub fn clear_metadata(&mut self) {
        self.name.clear();
        self.timestamp = None;
    }

    /// Quick debug summary including actor count and name.
    pub fn summary(&self) -> String {
        format!("Scene {{ name: '{}', actors: {} }}", self.name, self.actor_count())
    }

    /// Create a serializable snapshot of the scene containing every actor.
    fn snapshot(&self) -> SceneSnapshot {
        SceneSnapshot {
            name: self.name.clone(),
            timestamp: self.timestamp,
            actors: self
                .actors
                .iter()
                .map(|a| a.borrow().snapshot())
                .collect(),
        }
    }

    /// Save the scene to a JSON file (using actor snapshots).
    pub fn save_to_file<P: AsRef<std::path::Path>>(&self, path: P) -> Result<(), String> {
        let mut snap = self.snapshot();
        // ensure timestamp is set when saving
        if snap.timestamp.is_none() {
            snap.timestamp = Some(std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0));
        }
        let data = serde_json::to_string(&snap).map_err(|e| e.to_string())?;
        std::fs::write(path, data).map_err(|e| e.to_string())
    }

    /// Save the scene to a compressed binary file (gzipped json).
    pub fn save_to_binary<P: AsRef<std::path::Path>>(&self, path: P) -> Result<(), String> {
        let mut snap = self.snapshot();
        if snap.timestamp.is_none() {
            snap.timestamp = Some(std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0));
        }
        let uncompressed = serde_json::to_vec(&snap).map_err(|e| e.to_string())?;
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&uncompressed).map_err(|e| e.to_string())?;
        let compressed = encoder.finish().map_err(|e| e.to_string())?;
        std::fs::write(path, compressed).map_err(|e| e.to_string())
    }

    /// Add an actor to this scene. Requires owning `Rc` for both scene and actor
    /// so we can set the actor's weak scene pointer correctly.
    pub fn add_actor(scene_rc: &Rc<RefCell<Scen>>, actor: Rc<RefCell<Actor>>) {
        actor.borrow_mut().pscen = Some(Rc::downgrade(scene_rc));
        scene_rc.borrow_mut().actors.push(actor);
    }

    /// Remove an actor by index; returns removed actor if exists.
    pub fn remove_actor(&mut self, idx: usize) -> Option<Rc<RefCell<Actor>>> {
        if idx < self.actors.len() {
            Some(self.actors.remove(idx))
        } else {
            None
        }
    }

    /// Number of actors currently in the scene.
    pub fn actor_count(&self) -> usize {
        self.actors.len()
    }

    /// Iterate actor IDs for debug.
    pub fn actor_ids(&self) -> Vec<i32> {
        self.actors
            .iter()
            .map(|a| a.borrow().arid)
            .collect()
    }

    /// Find an actor by its `arid`. Returns a clone of the Rc if found.
    pub fn find_actor_by_id(&self, arid: i32) -> Option<Rc<RefCell<Actor>>> {
        for actor in &self.actors {
            if actor.borrow().arid == arid {
                return Some(Rc::clone(actor));
            }
        }
        None
    }

    /// Locate the index of an actor by ID within the scene array.
    pub fn find_actor_index(&self, arid: i32) -> Option<usize> {
        self.actors.iter().position(|a| a.borrow().arid == arid)
    }

    /// Remove an actor by its ID. Returns the removed actor if present.
    pub fn remove_actor_by_id(&mut self, arid: i32) -> Option<Rc<RefCell<Actor>>> {
        if let Some(idx) = self.find_actor_index(arid) {
            return Some(self.actors.remove(idx));
        }
        None
    }

    /// Clear all actors from this scene.
    pub fn clear(&mut self) {
        self.actors.clear();
    }

    /// Reconstruct a scene from a snapshot file previously created by
    /// [`save_to_file`]. Returns an `Rc<RefCell<Scen>>` since scenes are
    /// typically manipulated via shared ownership.
    pub fn load_from_file<P: AsRef<std::path::Path>>(path: P) -> Result<Rc<RefCell<Scen>>, String> {
        let data = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let snap: SceneSnapshot = serde_json::from_str(&data).map_err(|e| e.to_string())?;
        let scene_rc = Rc::new(RefCell::new(Scen::new()));
        // restore metadata
        scene_rc.borrow_mut().name = snap.name.clone();
        scene_rc.borrow_mut().timestamp = snap.timestamp;
        for actor_snap in snap.actors {
            let actor = Actor::from_snapshot(actor_snap).into_rc();
            Scen::add_actor(&scene_rc, actor);
        }
        Ok(scene_rc)
    }

    /// Load a scene from a compressed binary file previously created by
    /// [`save_to_binary`].
    pub fn load_from_binary<P: AsRef<std::path::Path>>(path: P) -> Result<Rc<RefCell<Scen>>, String> {
        let compressed = std::fs::read(path).map_err(|e| e.to_string())?;
        let mut decoder = GzDecoder::new(&compressed[..]);
        let mut decompressed = Vec::new();
        std::io::copy(&mut decoder, &mut decompressed).map_err(|e| e.to_string())?;
        let snap: SceneSnapshot = serde_json::from_slice(&decompressed).map_err(|e| e.to_string())?;
        let scene_rc = Rc::new(RefCell::new(Scen::new()));
        // restore metadata
        scene_rc.borrow_mut().name = snap.name.clone();
        scene_rc.borrow_mut().timestamp = snap.timestamp;
        for actor_snap in snap.actors {
            let actor = Actor::from_snapshot(actor_snap).into_rc();
            Scen::add_actor(&scene_rc, actor);
        }
        Ok(scene_rc)
    }
}

/// Helper snapshot used for serialization; placed at module scope.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct Snapshot {
    // identifiers & tags
    pub tag_tmpl: Option<Tag>,
    pub tag_snd: Option<Tag>,
    pub arid: i32,

    // lifetime & playback state
    pub nfrm_first: i32,
    pub nfrm_last: i32,
    pub nfrm_cur: i32,
    pub anid_cur: i32,
    pub ccel_cur: i32,
    pub celn_cur: i32,
    pub iaev_cur: i32,
    pub iaev_frm_min: i32,
    pub iaev_actn_cur: i32,
    pub iaev_add_cur: i32,

    // location/route
    pub dxyz_full_rte: Xyz,
    pub dxyz_rte: Xyz,
    pub dxyz_subrte: Xyz,
    pub rtel_cur: Rtel,
    pub xyz_cur: Xyz,
    pub dwr_step: f32,

    // flags
    pub f_on_stage: bool,
    pub f_frozen: bool,
    pub f_life_dirty: bool,
    pub f_prerendered: bool,
    pub f_use_bmat34_cur: bool,
    pub f_mode_record: bool,
    pub f_time_frozen: bool,

    // transform state
    pub xfrm: Xfrm,

    // container contents
    pub route: Vec<Rpt>,
    pub events: Vec<Aev>,
    pub sound_motions: Vec<Smm>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug)]
pub struct SceneSnapshot {
    pub name: String,
    pub timestamp: Option<u64>,
    pub actors: Vec<Snapshot>,
}

#[derive(Debug, Clone)]
pub struct Actor {
    // Components of an actor
    pub pggaev: Option<Rc<RefCell<Gg>>>,
    pub pglrpt: Option<Rc<RefCell<Gl<Rpt>>>>,
    pub ptmpl: Option<Rc<RefCell<Tmpl>>>,
    pub pbody: Option<Rc<RefCell<Body>>>,
    pub tag_tmpl: Option<Tag>,
    pub tag_snd: Option<Tag>,
    pub pscen: Option<Weak<RefCell<Scen>>>,
    pub dxyz_full_rte: Xyz,
    pub nfrm_first: i32,
    pub arid: i32,
    pub grfactn: u32,

    // Frame Dependent State Information
    pub dxyz_rte: Xyz,
    pub dxyz_subrte: Xyz,
    pub f_on_stage: bool,
    pub f_frozen: bool,
    pub f_life_dirty: bool,
    pub f_prerendered: bool,
    pub f_use_bmat34_cur: bool,
    pub dwr_step: f32,
    pub anid_cur: i32,
    pub ccel_cur: i32,
    pub celn_cur: i32,
    pub nfrm_cur: i32,
    pub nfrm_last: i32,
    pub iaev_cur: i32,
    pub iaev_frm_min: i32,
    pub iaev_actn_cur: i32,
    pub iaev_add_cur: i32,
    pub rtel_cur: Rtel,
    pub xyz_cur: Xyz,
    pub xfrm: Xfrm,
    pub pglsmm: Option<Rc<RefCell<Gl<Smm>>>>,

    // Path Recording State Information
    pub rtel_insert: Rtel,
    pub ts_insert: u32,
    pub f_mode_record: bool,
    pub f_rejoin: bool,
    pub f_path_inserted: bool,
    pub f_time_frozen: bool,
    pub dnfrm_gap: i32,
    pub dxyz_raw: Xyz,
}

impl Default for Actor {
    fn default() -> Self {
        Self {
            pggaev: None,
            pglrpt: None,
            ptmpl: None,
            pbody: None,
            tag_tmpl: None,
            tag_snd: None,
            pscen: None,
            dxyz_full_rte: Xyz::default(),
            nfrm_first: KNFRM_INVALID,
            arid: ARID_NIL,
            grfactn: 0,

            dxyz_rte: Xyz::default(),
            dxyz_subrte: Xyz::default(),
            f_on_stage: false,
            f_frozen: false,
            f_life_dirty: false,
            f_prerendered: false,
            f_use_bmat34_cur: false,
            dwr_step: 0.0,
            anid_cur: 0,
            ccel_cur: 0,
            celn_cur: 0,
            nfrm_cur: KNFRM_INVALID,
            nfrm_last: KLW_MIN,
            iaev_cur: -1,
            iaev_frm_min: -1,
            iaev_actn_cur: -1,
            iaev_add_cur: -1,
            rtel_cur: Rtel::default(),
            xyz_cur: Xyz::default(),
            xfrm: Xfrm::default(),
            pglsmm: None,

            rtel_insert: Rtel::default(),
            ts_insert: 0,
            f_mode_record: false,
            f_rejoin: false,
            f_path_inserted: false,
            f_time_frozen: false,
            dnfrm_gap: 0,
            dxyz_raw: Xyz::default(),
        }
    }
}

impl Actor {
    /// Create a new `Actor` mirroring the C++ constructor's sentinel initialization.
    pub fn new() -> Self {
        Self::default()
    }

    // ============================================================================
    // ACCESSORS (Getters)
    // ============================================================================

    /// Get the unique actor ID.
    /// Maps to C++: `long Arid(void)`
    pub fn arid(&self) -> i32 {
        self.arid
    }

    /// Check if actor is on stage (visible in the scene).
    /// Maps to C++: `bool FOnStage(void)`
    pub fn is_on_stage(&self) -> bool {
        self.f_on_stage
    }

    /// Check if actor is frozen (not moving on path).
    /// Maps to C++: `bool FFrozen(void)`
    pub fn is_frozen(&self) -> bool {
        self.f_frozen
    }

    /// Check if actor lifetime marker is dirty and needs recomputation.
    /// Maps to C++: `bool _fLifeDirty`
    pub fn is_life_dirty(&self) -> bool {
        self.f_life_dirty
    }

    /// Check if actor is prerendered.
    /// Maps to C++: `bool FPrerendered(void)`
    pub fn is_prerendered(&self) -> bool {
        self.f_prerendered
    }

    /// Check if time is frozen for this actor.
    /// Maps to C++: `bool FTimeFrozen(void)`
    pub fn is_time_frozen(&self) -> bool {
        self.f_time_frozen
    }

    /// Check if actor is in record mode.
    /// Maps to C++: `bool FIsModeRecord(void)`
    pub fn is_mode_record(&self) -> bool {
        self.f_mode_record
    }

    /// Get the current action ID.
    /// Maps to C++: `long AnidCur(void)`
    pub fn anid_cur(&self) -> i32 {
        self.anid_cur
    }

    /// Get the current cel (animation frame) index.
    /// Maps to C++: `long CelnCur(void)`
    pub fn celn_cur(&self) -> i32 {
        self.celn_cur
    }

    /// Get the current absolute frame number.
    /// Maps to C++: stored in `_nfrmCur`
    pub fn nfrm_cur(&self) -> i32 {
        self.nfrm_cur
    }

    /// Get the first frame of this actor's lifetime.
    /// Maps to C++: stored in `_nfrmFirst`
    pub fn nfrm_first(&self) -> i32 {
        self.nfrm_first
    }

    /// Get the latest known frame for this actor.
    /// Maps to C++: stored in `_nfrmLast`
    pub fn nfrm_last(&self) -> i32 {
        self.nfrm_last
    }

    /// Get the template tag.
    /// Maps to C++: `void GetTagTmpl(PTAG ptag)`
    pub fn tag_tmpl(&self) -> Option<Tag> {
        self.tag_tmpl.clone()
    }

    /// Get the entrance sound tag.
    /// Maps to C++: stored in `_tagSnd`
    pub fn tag_snd(&self) -> Option<Tag> {
        self.tag_snd.clone()
    }

    /// Get the current step size on the route.
    /// Maps to C++: stored in `_dwrStep`
    pub fn dwr_step(&self) -> f32 {
        self.dwr_step
    }

    /// Get the current route terminal location.
    /// Maps to C++: stored in `_rtelCur`
    pub fn rtel_cur(&self) -> Rtel {
        self.rtel_cur
    }

    /// Get the current position/location.
    /// Maps to C++: stored in `_xyzCur`
    pub fn xyz_cur(&self) -> Xyz {
        self.xyz_cur
    }

    /// Get the full route origin.
    /// Maps to C++: stored in `_dxyzFullRte`
    pub fn dxyz_full_rte(&self) -> Xyz {
        self.dxyz_full_rte
    }

    /// Get the current route offset (full + subroute).
    /// Maps to C++: stored in `_dxyzRte`
    pub fn dxyz_rte(&self) -> Xyz {
        self.dxyz_rte
    }

    /// Get the current frame's transformation state.
    /// Maps to C++: stored in `_xfrm`
    pub fn xfrm(&self) -> &Xfrm {
        &self.xfrm
    }

    // ============================================================================
    // SETTERS
    // ============================================================================

    /// Set the unique actor ID.
    /// Maps to C++: `void SetArid(long arid)`
    pub fn set_arid(&mut self, arid: i32) {
        self.arid = arid;
    }

    /// Mark the actor's lifetime as dirty (needs recomputation).
    /// Maps to C++: `void SetLifeDirty(void)`
    pub fn set_life_dirty(&mut self) {
        self.f_life_dirty = true;
    }

    /// Set whether actor is prerendered.
    /// Maps to C++: `void SetPrerendered(bool fPrerendered)`
    pub fn set_prerendered(&mut self, prerendered: bool) {
        self.f_prerendered = prerendered;
    }

    /// Set whether time is frozen for this actor.
    /// Maps to C++: `void SetTimeFreeze(bool fTimeFrozen)`
    pub fn set_time_freeze(&mut self, frozen: bool) {
        self.f_time_frozen = frozen;
    }

    /// Set the template tag.
    /// Maps to C++: stored member `_tagTmpl`
    pub fn set_tag_tmpl(&mut self, tag: Option<Tag>) {
        self.tag_tmpl = tag;
    }

    /// Set the entrance sound tag.
    /// Maps to C++: stored member `_tagSnd`
    pub fn set_tag_snd(&mut self, tag: Option<Tag>) {
        self.tag_snd = tag;
    }

    /// Set the current action ID.
    /// Maps to C++: stored member `_anidCur`
    pub fn set_anid_cur(&mut self, anid: i32) {
        self.anid_cur = anid;
    }

    /// Set the current cel index.
    /// Maps to C++: stored member `_celnCur`
    pub fn set_celn_cur(&mut self, celn: i32) {
        self.celn_cur = celn;
    }

    /// Set the current frame number.
    /// Maps to C++: stored member `_nfrmCur`
    pub fn set_nfrm_cur(&mut self, nfrm: i32) {
        self.nfrm_cur = nfrm;
    }

    /// Set the first frame of this actor's lifetime.
    /// Maps to C++: stored member `_nfrmFirst`
    pub fn set_nfrm_first(&mut self, nfrm: i32) {
        self.nfrm_first = nfrm;
    }

    /// Set the latest known frame for this actor.
    /// Maps to C++: stored member `_nfrmLast`
    pub fn set_nfrm_last(&mut self, nfrm: i32) {
        self.nfrm_last = nfrm;
    }

    /// Set the step size on the route.
    /// Maps to C++: stored member `_dwrStep`
    pub fn set_dwr_step(&mut self, dwr: f32) {
        self.dwr_step = dwr;
    }

    /// Set the current route terminal location.
    /// Maps to C++: stored member `_rtelCur`
    pub fn set_rtel_cur(&mut self, rtel: Rtel) {
        self.rtel_cur = rtel;
    }

    /// Set the current position/location.
    /// Maps to C++: stored member `_xyzCur`
    pub fn set_xyz_cur(&mut self, xyz: Xyz) {
        self.xyz_cur = xyz;
    }

    /// Set the full route origin.
    /// Maps to C++: stored member `_dxyzFullRte`
    pub fn set_dxyz_full_rte(&mut self, xyz: Xyz) {
        self.dxyz_full_rte = xyz;
    }

    /// Set the current route offset (full + subroute).
    /// Maps to C++: stored member `_dxyzRte`
    pub fn set_dxyz_rte(&mut self, xyz: Xyz) {
        self.dxyz_rte = xyz;
    }

    /// Set whether actor is on stage.
    /// Maps to C++: stored member `_fOnStage`
    pub fn set_on_stage(&mut self, on_stage: bool) {
        self.f_on_stage = on_stage;
    }

    /// Set whether actor is frozen.
    /// Maps to C++: stored member `_fFrozen`
    pub fn set_frozen(&mut self, frozen: bool) {
        self.f_frozen = frozen;
    }

    // ============================================================================
    // STATE QUERIES & HELPERS
    // ============================================================================

    /// Check if the actor is in a valid/initialized state.
    /// Returns true if arid is not NIL and at least one frame range is set.
    pub fn is_valid(&self) -> bool {
        self.arid != ARID_NIL && (self.nfrm_first != KNFRM_INVALID || self.nfrm_last != KLW_MIN)
    }

    /// Check if the actor has a template assigned.
    pub fn has_template(&self) -> bool {
        self.ptmpl.is_some()
    }

    /// Check if the actor has a body assigned.
    pub fn has_body(&self) -> bool {
        self.pbody.is_some()
    }

    /// Check if the actor has a scene assigned.
    pub fn has_scene(&self) -> bool {
        self.pscen.as_ref().and_then(Weak::upgrade).is_some()
    }

    /// Check if the actor has events.
    pub fn has_events(&self) -> bool {
        self.pggaev.is_some()
    }

    /// Check if the actor has a route.
    pub fn has_route(&self) -> bool {
        self.pglrpt.is_some()
    }

    /// Check if the actor has sound motion match entries.
    pub fn has_sound_motions(&self) -> bool {
        self.pglsmm.is_some()
    }


    /// Create a serializable snapshot of the actor state.
    fn snapshot(&self) -> Snapshot {
        let route = if let Some(p) = &self.pglrpt {
            p.borrow().items.clone()
        } else {
            Vec::new()
        };
        let events = if let Some(p) = &self.pggaev {
            p.borrow().events.clone()
        } else {
            Vec::new()
        };
        let sound_motions = if let Some(p) = &self.pglsmm {
            p.borrow().items.clone()
        } else {
            Vec::new()
        };
        Snapshot {
            tag_tmpl: self.tag_tmpl.clone(),
            tag_snd: self.tag_snd.clone(),
            arid: self.arid,
            nfrm_first: self.nfrm_first,
            nfrm_last: self.nfrm_last,
            nfrm_cur: self.nfrm_cur,
            anid_cur: self.anid_cur,
            ccel_cur: self.ccel_cur,
            celn_cur: self.celn_cur,
            iaev_cur: self.iaev_cur,
            iaev_frm_min: self.iaev_frm_min,
            iaev_actn_cur: self.iaev_actn_cur,
            iaev_add_cur: self.iaev_add_cur,
            dxyz_full_rte: self.dxyz_full_rte,
            dxyz_rte: self.dxyz_rte,
            dxyz_subrte: self.dxyz_subrte,
            rtel_cur: self.rtel_cur,
            xyz_cur: self.xyz_cur,
            dwr_step: self.dwr_step,
            f_on_stage: self.f_on_stage,
            f_frozen: self.f_frozen,
            f_life_dirty: self.f_life_dirty,
            f_prerendered: self.f_prerendered,
            f_use_bmat34_cur: self.f_use_bmat34_cur,
            f_mode_record: self.f_mode_record,
            f_time_frozen: self.f_time_frozen,
            xfrm: self.xfrm.clone(),
            route,
            events,
            sound_motions,
        }
    }

    /// Reconstruct actor from a snapshot.
    fn from_snapshot(s: Snapshot) -> Self {
        let mut a = Actor::new();
        a.tag_tmpl = s.tag_tmpl;
        a.tag_snd = s.tag_snd;
        a.arid = s.arid;
        a.nfrm_first = s.nfrm_first;
        a.nfrm_last = s.nfrm_last;
        a.nfrm_cur = s.nfrm_cur;
        a.anid_cur = s.anid_cur;
        a.ccel_cur = s.ccel_cur;
        a.celn_cur = s.celn_cur;
        a.iaev_cur = s.iaev_cur;
        a.iaev_frm_min = s.iaev_frm_min;
        a.iaev_actn_cur = s.iaev_actn_cur;
        a.iaev_add_cur = s.iaev_add_cur;
        a.dxyz_full_rte = s.dxyz_full_rte;
        a.dxyz_rte = s.dxyz_rte;
        a.dxyz_subrte = s.dxyz_subrte;
        a.rtel_cur = s.rtel_cur;
        a.xyz_cur = s.xyz_cur;
        a.dwr_step = s.dwr_step;
        a.f_on_stage = s.f_on_stage;
        a.f_frozen = s.f_frozen;
        a.f_life_dirty = s.f_life_dirty;
        a.f_prerendered = s.f_prerendered;
        a.f_use_bmat34_cur = s.f_use_bmat34_cur;
        a.f_mode_record = s.f_mode_record;
        a.f_time_frozen = s.f_time_frozen;
        a.xfrm = s.xfrm.clone();
        if !s.route.is_empty() || !s.events.is_empty() || !s.sound_motions.is_empty() {
            let _ = a.create_groups();
            if let Some(p) = &a.pglrpt {
                p.borrow_mut().items = s.route.clone();
            }
            if let Some(p) = &a.pggaev {
                p.borrow_mut().events = s.events.clone();
            }
            if let Some(p) = &a.pglsmm {
                p.borrow_mut().items = s.sound_motions.clone();
            }
        }
        a
    }

    /// Save actor state to a JSON file.
    ///
    /// Uses `serde_json` to produce readable text. See
    /// [`save_to_binary`] for compact/binary format.
    pub fn save_to_file<P: AsRef<std::path::Path>>(&self, path: P) -> Result<(), String> {
        let snap = self.snapshot();
        let json = serde_json::to_string_pretty(&snap).map_err(|e| e.to_string())?;
        std::fs::write(path, json).map_err(|e| e.to_string())
    }

    /// Save actor state to a compressed binary file.
    ///
    /// The snapshot is first serialized to JSON bytes then gzipped. This keeps
    /// the format simple but reduces the on‑disk size.
    pub fn save_to_binary<P: AsRef<std::path::Path>>(&self, path: P) -> Result<(), String> {
        let snap = self.snapshot();
        let uncompressed = serde_json::to_vec(&snap).map_err(|e| e.to_string())?;
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&uncompressed).map_err(|e| e.to_string())?;
        let compressed = encoder.finish().map_err(|e| e.to_string())?;
        std::fs::write(path, compressed).map_err(|e| e.to_string())
    }

    /// Load actor from a JSON file previously created by `save_to_file`.
    ///
    /// Returns a new `Actor` reconstructed from the snapshot.
    pub fn load_from_file<P: AsRef<std::path::Path>>(path: P) -> Result<Self, String> {
        let data = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let snap: Snapshot = serde_json::from_str(&data).map_err(|e| e.to_string())?;
        Ok(Self::from_snapshot(snap))
    }

    /// Load actor state from a compressed binary file created by [`save_to_binary`].
    ///
    /// The data is expected to be gzipped JSON bytes.
    pub fn load_from_binary<P: AsRef<std::path::Path>>(path: P) -> Result<Self, String> {
        let compressed = std::fs::read(path).map_err(|e| e.to_string())?;
        let mut decoder = GzDecoder::new(&compressed[..]);
        let mut decompressed = Vec::new();
        std::io::copy(&mut decoder, &mut decompressed).map_err(|e| e.to_string())?;
        let snap: Snapshot = serde_json::from_slice(&decompressed).map_err(|e| e.to_string())?;
        Ok(Self::from_snapshot(snap))
    }

    /// Reset the actor to initial state (like the constructor).
    /// Clears all fields and reinitializes sentinels.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Get a quick summary of the actor's current state for debugging.
    pub fn summary(&self) -> String {
        format!(
            "Actor {{ arid: {}, on_stage: {}, frozen: {}, nfrm_cur: {}, nfrm_first: {}, nfrm_last: {} }}",
            self.arid, self.f_on_stage, self.f_frozen, self.nfrm_cur, self.nfrm_first, self.nfrm_last
        )
    }

    // ============================================================================
    // ROUTE & EVENT MANAGEMENT
    // ============================================================================

    /// Add a route point to the actor's path.
    /// Maps to C++: `bool _FInsertGgRpt(long irpt, RPT *prpt, BRS dwrPrior)`
    /// 
    /// In a full implementation, this would insert into the GL route container.
    /// For now, simulates adding a route point and marks route as modified.
    pub fn add_route_point(&mut self, rpt: Rpt) -> Result<(), String> {
        if self.pglrpt.is_none() {
            self.create_groups()?;
        }
        // push into the real route container if present
        if let Some(pgl) = &self.pglrpt {
            pgl.borrow_mut().items.push(rpt);
        }
        self.f_life_dirty = true;
        Ok(())
    }

    /// Clear all route points from the actor's path.
    /// Maps to C++: conceptual cleanup (no direct C++ equivalent shown).
    /// 
    /// Resets the route to empty state.
    pub fn clear_route(&mut self) {
        self.pglrpt = None;
        self.rtel_cur = Rtel::default();
        self.f_life_dirty = true;
    }

    /// Move the actor along its route by a given distance.
    /// Maps to C++: `void _AdvanceRtel(BRS dwrStep, RTEL *prtel, ...)`
    /// 
    /// Updates the route terminal location based on step distance.
    pub fn move_along_route(&mut self, dwr_step: f32) -> Result<(), String> {
        if self.pglrpt.is_none() {
            return Err("No route defined".to_string());
        }
        // Update route offset
        self.rtel_cur.dwr_offset += dwr_step;
        self.dwr_step = dwr_step;
        Ok(())
    }

    /// Get the actor's current position on the route.
    /// Maps to C++: stored in `_rtelCur` and `_xyzCur`
    pub fn route_location(&self) -> (Rtel, Xyz) {
        (self.rtel_cur, self.xyz_cur)
    }

    /// Add an event to the actor's event list.
    /// Maps to C++: `bool _FAddDoAev(long aetNew, long kcbNew, void *pvVar)`
    /// 
    /// In a full implementation, this would insert an AEV into the GG.
    /// For now, simulates adding and marks timeline as dirty.
    pub fn add_event(&mut self, aev: Aev) -> Result<(), String> {
        if self.pggaev.is_none() {
            self.create_groups()?;
        }
        // push into the real event container
        if let Some(pggaev) = &self.pggaev {
            pggaev.borrow_mut().events.push(aev);
        }
        // update timeline regardless (we already know frame)
        if aev.nfrm < self.nfrm_first || self.nfrm_first == KNFRM_INVALID {
            self.nfrm_first = aev.nfrm;
        }
        if aev.nfrm > self.nfrm_last || self.nfrm_last == KLW_MIN {
            self.nfrm_last = aev.nfrm;
        }
        self.f_life_dirty = true;
        Ok(())
    }

    /// Remove an event from the actor's event list.
    /// Maps to C++: `void _RemoveAev(long iaev, bool fUpdateState)`
    /// 
    /// Marks the timeline as needing recomputation.
    pub fn remove_event(&mut self, _aev_index: i32) -> Result<(), String> {
        if let Some(pggaev) = &self.pggaev {
            let mut gg = pggaev.borrow_mut();
            if _aev_index < 0 || (_aev_index as usize) >= gg.events.len() {
                return Err("Invalid event index".to_string());
            }
            gg.events.remove(_aev_index as usize);
            self.f_life_dirty = true;
            return Ok(());
        }
        Err("No events to remove".to_string())
    }

    /// Clear all events from the actor's timeline.
    /// Maps to C++: conceptual cleanup.
    pub fn clear_events(&mut self) {
        self.pggaev = None;
        self.nfrm_first = KNFRM_INVALID;
        self.nfrm_last = KLW_MIN;
        self.iaev_cur = -1;
        self.iaev_frm_min = -1;
        self.f_life_dirty = true;
    }

    /// Add a sound-motion match entry to the actor's SMM list.
    /// Maps to C++: `_FInsertSmm(long iaev)` (insert based on current event index)
    /// 
    /// In a full implementation the SMM would include action/cel references
    /// and be inserted in parallel with event processing. Here we simply
    /// allocate the container and mark lifetime dirty.
    pub fn add_sound_motion(&mut self, smm: Smm) -> Result<(), String> {
        if self.pglsmm.is_none() {
            self.create_groups()?;
        }
        if let Some(pgl) = &self.pglsmm {
            pgl.borrow_mut().items.push(smm);
        }
        self.f_life_dirty = true;
        Ok(())
    }

    /// Clear all sound-motion match entries.
    pub fn clear_sound_motions(&mut self) {
        self.pglsmm = None;
        self.f_life_dirty = true;
    }

    /// Find an event at or after a given frame number.
    /// Maps to C++: `bool _FFindNextAevAet(long aet, long iaevCur, long *piaevAdd)`
    /// 
    /// Returns the estimated index of the next event (conceptual).
    pub fn find_event_after(&self, nfrm: i32) -> Option<i32> {
        if let Some(pggaev) = &self.pggaev {
            for (idx, ev) in pggaev.borrow().events.iter().enumerate() {
                if ev.nfrm >= nfrm {
                    return Some(idx as i32);
                }
            }
            None
        } else {
            None
        }
    }

    /// Compute the actor's lifetime (first and last valid frames).
    /// Maps to C++: `bool _FComputeLifetime(long *pnfrmLast)` – this C++ method
    /// walks through the event list and optionally the route and SMM groups
    /// to determine the earliest and latest frames the actor occupies. The
    /// Rust version is simplified and currently only considers events, but the
    /// same dirty‑flag semantics are preserved.
    pub fn compute_lifetime(&mut self) -> Result<(), String> {
        if self.pggaev.is_none() && self.pglrpt.is_none() && self.pglsmm.is_none() {
            return Err("No events, route, or sound motions to compute lifetime from".to_string());
        }
        // derive timeline from available data
        let mut first = KNFRM_INVALID;
        let mut last = KLW_MIN;
        if let Some(pggaev) = &self.pggaev {
            for ev in &pggaev.borrow().events {
                if first == KNFRM_INVALID || ev.nfrm < first {
                    first = ev.nfrm;
                }
                if ev.nfrm > last {
                    last = ev.nfrm;
                }
            }
        }
        // (route and smm could influence lifetime too; omitted for brevity)
        if first != KNFRM_INVALID {
            self.nfrm_first = first;
        }
        if last != KLW_MIN {
            self.nfrm_last = last;
        }
        self.f_life_dirty = false;
        Ok(())
    }

    // ============================================================================
    // FRAME ANIMATION & PLAYBACK
    // ============================================================================

    /// Advance the actor to a specific frame number.
    /// Maps to C++: `bool FGotoFrame(long nfrm, bool *pfSoundInFrame)` – the
    /// heart of the playback loop. In C++, this routine would update the
    /// current event pointer, check for sound actions, and perform various
    /// per‑frame computations such as route stepping. Our implementation
    /// currently only validates frame bounds and returns whether an event
    /// exists at or after the target frame.
    pub fn goto_frame(&mut self, nfrm: i32) -> Result<bool, String> {
        if nfrm < self.nfrm_first && self.nfrm_first != KNFRM_INVALID {
            return Err("Frame before actor's lifetime".to_string());
        }
        if nfrm > self.nfrm_last && self.nfrm_last != KLW_MIN {
            return Err("Frame after actor's lifetime".to_string());
        }
        
        self.nfrm_cur = nfrm;
        
        // Search for events at this frame (simplified: just check if any exist)
        let has_sound = self.find_event_after(nfrm).is_some();
        Ok(has_sound)
    }

    /// Advance to the next frame.
    /// Maps to C++: `bool FReplayFrame(long grfscen)` – invoked repeatedly by
    /// the scene playback engine with flags describing the scene state. The
    /// C++ version handles animation progression and event triggering; here we
    /// simply call [`goto_frame`] with `nfrm_cur + 1`.
    pub fn next_frame(&mut self) -> Result<(), String> {
        let next_nfrm = self.nfrm_cur.saturating_add(1);
        self.goto_frame(next_nfrm)?;
        Ok(())
    }

    /// Rewind the actor to the beginning.
    /// Maps to C++: `void _SetStateRewound(void)` (already implemented, but alias)
    /// This C++ helper resets all frame pointers and event indices; we mimic
    /// it by updating the frame counters and leaving groups intact.
    pub fn rewind(&mut self) {
        if self.nfrm_first != KNFRM_INVALID && self.nfrm_first != KLW_MAX {
            self.nfrm_cur = self.nfrm_first;
        } else {
            self.nfrm_cur = 0;
        }
    }

    /// Verify the actor is ready for playback (lifetime computed, groups exist).
    /// Maps to C++: implicit checks in FGotoFrame.
    pub fn is_playback_ready(&self) -> bool {
        !self.f_life_dirty 
            && self.pggaev.is_some()
            && self.nfrm_first != KNFRM_INVALID
    }

    /// Get the actor's playback progress as a percentage (0.0 to 1.0).
    /// Useful for UI/debugging.
    pub fn playback_progress(&self) -> f32 {
        if self.nfrm_first == KNFRM_INVALID || self.nfrm_last == KLW_MIN {
            return 0.0;
        }
        let duration = (self.nfrm_last - self.nfrm_first).max(1);
        let elapsed = (self.nfrm_cur - self.nfrm_first).max(0);
        (elapsed as f32) / (duration as f32)
    }

    /// Set the current action and cel for animation.
    /// Maps to C++: `bool FSetActionCore(long anid, long celn, bool fFreeze)`
    pub fn set_action(&mut self, anid: i32, celn: i32) -> Result<(), String> {
        if self.tag_tmpl.is_none() {
            return Err("No template assigned".to_string());
        }
        self.anid_cur = anid;
        self.celn_cur = celn;
        Ok(())
    }

    /// Place the actor on stage.
    /// Maps to C++: `bool FAddOnStageCore(void)`
    pub fn add_on_stage(&mut self) -> Result<(), String> {
        if !self.is_initialized() {
            return Err("Actor not fully initialized".to_string());
        }
        self.f_on_stage = true;
        self.compute_lifetime()?;
        Ok(())
    }

    /// Remove the actor from stage.
    /// Maps to C++: `bool FRemFromStageCore(void)`
    pub fn remove_from_stage(&mut self) -> Result<(), String> {
        self.f_on_stage = false;
        Ok(())
    }

    // ============================================================================
    // LIFECYCLE METHODS (Initialization & State Management)
    // ============================================================================

    /// Factory method: create a new actor with a template tag.
    /// Maps to C++: `static PACTR PactrNew(TAG *ptagTmpl)`
    /// 
    /// Returns a new Actor initialized with the given template tag.
    /// To fully initialize, call `init_from_template()` and `init_state()`.
    pub fn with_template(tag: Tag) -> Result<Self, String> {
        let mut actor = Self::default();
        actor.tag_tmpl = Some(tag);
        Ok(actor)
    }

    /// Initialize actor from a template tag (allocation & setup phase).
    /// Maps to C++: `bool _FInit(TAG *ptmplTag)`
    /// 
    /// This simulates file I/O and template loading that would happen in C++.
    /// In a full implementation, this would:
    /// - Load template from persistent storage via the tag
    /// - Set up internal references to BODY, TMPL, etc.
    /// - Initialize resource pointers
    /// 
    /// For now, returns Ok if template tag is set.
    pub fn init_from_template(&mut self, tag: &Tag) -> Result<(), String> {
        if tag.sid < 0 && tag.sid != KSID_INVALID {
            return Err("Invalid or missing template tag".to_string());
        }
        self.tag_tmpl = Some(tag.clone());
        self.f_life_dirty = true;
        Ok(())
    }

    /// Create internal GG (events) and GL (route/sounds) containers.
    /// Maps to C++: `bool _FCreateGroups(void)`
    /// 
    /// Sets up the internal data structures that hold events and route data.
    /// In a Rust idiomatic approach, this initializes the Rc<RefCell<>> pointers.
    pub fn create_groups(&mut self) -> Result<(), String> {
        // Lazily create the groups if not already present
        if self.pggaev.is_none() {
            self.pggaev = Some(Rc::new(RefCell::new(Gg::new())));
        }
        if self.pglrpt.is_none() {
            self.pglrpt = Some(Rc::new(RefCell::new(Gl::new())));
        }
        if self.pglsmm.is_none() {
            self.pglsmm = Some(Rc::new(RefCell::new(Gl::new())));
        }
        Ok(())
    }

    /// Initialize the transformation state (rotation and scaling).
    /// Maps to C++: `void _InitXfrm(void)`
    /// 
    /// Sets up identity transformation, clears rotation, and initializes scaling.
    pub fn init_xfrm(&mut self) {
        self.xfrm = Xfrm {
            bmat34_fwd: Bmat34::identity(),
            aevpull: AevPull::default(),
            r_scale_step: 1.0,
            bmat34_cur: Bmat34::identity(),
            xa_path: 0.0,
            ya_path: 0.0,
            za_path: 0.0,
        };
        self.f_use_bmat34_cur = false;
    }

    /// Initialize only the rotation part of the transformation.
    /// Maps to C++: `void _InitXfrmRot(BMAT34 *pbmat34)`
    /// 
    /// Sets the forward rotation matrix and clears angle components.
    pub fn init_xfrm_rot(&mut self, bmat: Bmat34) {
        self.xfrm.bmat34_fwd = bmat;
        self.xfrm.xa_path = 0.0;
        self.xfrm.ya_path = 0.0;
        self.xfrm.za_path = 0.0;
    }

    /// Initialize the actor's state (frames, positions, flags).
    /// Maps to C++: `void _InitState(void)`
    /// 
    /// Resets the actor to a clean, unplayed state.
    pub fn init_state(&mut self) {
        self.nfrm_cur = KNFRM_INVALID;
        self.nfrm_last = KLW_MIN;
        self.nfrm_first = KNFRM_INVALID;
        self.f_on_stage = false;
        self.f_frozen = false;
        self.f_life_dirty = true;
        self.f_prerendered = false;
        self.f_use_bmat34_cur = false;
        self.f_mode_record = false;
        self.f_time_frozen = false;
        self.dxyz_rte = Xyz::zero();
        self.dxyz_subrte = Xyz::zero();
        self.anid_cur = 0;
        self.celn_cur = 0;
        self.iaev_cur = -1;
        self.iaev_frm_min = -1;
        self.iaev_actn_cur = -1;
        self.iaev_add_cur = -1;
        self.rtel_cur = Rtel::default();
        self.xyz_cur = Xyz::zero();
        self.init_xfrm();
    }

    /// Get a new origin point based on the full route.
    /// Maps to C++: `void _GetNewOrigin(BRS *pxr, BRS *pyr, BRS *pzr)`
    /// 
    /// Returns the calculated origin for a new actor placement.
    /// For now, returns the current full route origin.
    pub fn get_new_origin(&self) -> Xyz {
        self.dxyz_full_rte
    }

    /// Set the actor to "rewound" state (beginning of timeline).
    /// Maps to C++: `void _SetStateRewound(void)`
    /// 
    /// Resets playback position to frame 0, clears events.
    pub fn set_state_rewound(&mut self) {
        self.nfrm_cur = KNFRM_INVALID;
        self.nfrm_first = KNFRM_INVALID;
        self.nfrm_last = KLW_MIN;
        self.iaev_cur = 0;
        self.iaev_frm_min = 0;
        self.f_life_dirty = true;
    }

    /// Fully initialize a newly created actor (from template).
    /// Maps to C++ pattern: constructor + _FInit + _FCreateGroups + _InitState
    /// 
    /// This is a convenience method that performs the full initialization sequence.
    pub fn initialize(&mut self, tag: Tag) -> Result<(), String> {
        self.init_from_template(&tag)?;
        self.create_groups()?;
        self.init_state();
        self.set_state_rewound();
        Ok(())
    }

    /// Check if the actor is fully initialized and ready for playback.
    /// Returns true if template is set, groups exist, and state has been prepared.
    pub fn is_initialized(&self) -> bool {
        self.tag_tmpl.is_some()
            && self.pggaev.is_some()
            && self.pglrpt.is_some()
    }

    /// Convenience to create an `Rc<RefCell<Actor>>` for scene usage.
    pub fn into_rc(self) -> Rc<RefCell<Actor>> {
        Rc::new(RefCell::new(self))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actor_new_initializes_sentinels() {
        let a = Actor::new();
        assert_eq!(a.arid, ARID_NIL);
        assert!(a.tag_tmpl.is_none());
        assert!(a.tag_snd.is_none());
        assert_eq!(a.nfrm_cur, KNFRM_INVALID);
        assert_eq!(a.nfrm_first, KNFRM_INVALID);
        assert_eq!(a.nfrm_last, KLW_MIN);
        assert_eq!(a.f_life_dirty, false);
    }

    #[test]
    fn actor_accessors_return_correct_values() {
        let mut a = Actor::new();
        
        // Set up some known state
        a.arid = 42;
        a.nfrm_cur = 100;
        a.anid_cur = 5;
        a.f_on_stage = true;
        a.f_frozen = false;
        
        // Verify accessors return the same values
        assert_eq!(a.arid(), 42);
        assert_eq!(a.nfrm_cur(), 100);
        assert_eq!(a.anid_cur(), 5);
        assert!(a.is_on_stage());
        assert!(!a.is_frozen());
    }

    #[test]
    fn actor_setters_modify_state() {
        let mut a = Actor::new();
        
        // Use setters
        a.set_arid(99);
        a.set_nfrm_cur(250);
        a.set_anid_cur(10);
        a.set_on_stage(true);
        a.set_frozen(true);
        a.set_time_freeze(true);
        
        // Verify state changed
        assert_eq!(a.arid(), 99);
        assert_eq!(a.nfrm_cur(), 250);
        assert_eq!(a.anid_cur(), 10);
        assert!(a.is_on_stage());
        assert!(a.is_frozen());
        assert!(a.is_time_frozen());
    }

    #[test]
    fn actor_xyz_operations() {
        let mut a = Actor::new();
        let pos = Xyz::new(1.0, 2.0, 3.0);
        
        a.set_xyz_cur(pos);
        assert_eq!(a.xyz_cur(), pos);
        
        let pos2 = Xyz::zero();
        a.set_xyz_cur(pos2);
        assert_eq!(a.xyz_cur(), pos2);
    }

    #[test]
    fn actor_rtel_operations() {
        let mut a = Actor::new();
        let rtel = Rtel::new(5, 10.0, 200);
        
        a.set_rtel_cur(rtel);
        assert_eq!(a.rtel_cur(), rtel);
    }

    #[test]
    fn actor_tag_operations() {
        let mut a = Actor::new();
        
        // Initially none
        assert!(a.tag_tmpl().is_none());
        assert!(a.tag_snd().is_none());
        
        // Set tags
        let tag1 = Tag { sid: 1, pcrf: None, ctg: 100, cno: 200 };
        let tag2 = Tag { sid: 2, pcrf: None, ctg: 300, cno: 400 };
        
        a.set_tag_tmpl(Some(tag1.clone()));
        a.set_tag_snd(Some(tag2.clone()));
        
        // Compare field by field
        assert_eq!(a.tag_tmpl().map(|t| (t.sid, t.ctg, t.cno)), Some((1, 100, 200)));
        assert_eq!(a.tag_snd().map(|t| (t.sid, t.ctg, t.cno)), Some((2, 300, 400)));
    }

    #[test]
    fn actor_state_queries() {
        let mut a = Actor::new();
        
        // Fresh actor is not valid (arid is NIL)
        assert!(!a.is_valid());
        
        // Set arid to make it valid
        a.set_arid(42);
        a.set_nfrm_first(0);
        assert!(a.is_valid());
        
        // Check resource presence queries
        assert!(!a.has_template());
        assert!(!a.has_body());
        assert!(!a.has_scene());
        assert!(!a.has_events());
        assert!(!a.has_route());
    }

    #[test]
    fn actor_life_dirty_flag() {
        let mut a = Actor::new();
        assert!(!a.is_life_dirty());
        
        a.set_life_dirty();
        assert!(a.is_life_dirty());
    }

    #[test]
    fn actor_prerender_flag() {
        let mut a = Actor::new();
        assert!(!a.is_prerendered());
        
        a.set_prerendered(true);
        assert!(a.is_prerendered());
        
        a.set_prerendered(false);
        assert!(!a.is_prerendered());
    }

    #[test]
    fn actor_reset() {
        let mut a = Actor::new();
        
        // Modify state significantly
        a.set_arid(123);
        a.set_nfrm_cur(999);
        a.set_on_stage(true);
        a.set_frozen(true);
        
        assert_eq!(a.arid(), 123);
        assert!(a.is_on_stage());
        
        // Reset to defaults
        a.reset();
        
        assert_eq!(a.arid(), ARID_NIL);
        assert_eq!(a.nfrm_cur(), KNFRM_INVALID);
        assert!(!a.is_on_stage());
        assert!(!a.is_frozen());
    }

    #[test]
    fn actor_summary() {
        let mut a = Actor::new();
        a.set_arid(42);
        a.set_nfrm_cur(100);
        a.set_on_stage(true);
        
        let summary = a.summary();
        assert!(summary.contains("arid: 42"));
        assert!(summary.contains("on_stage: true"));
        assert!(summary.contains("nfrm_cur: 100"));
    }

    // ========================================
    // Lifecycle & Initialization Tests
    // ========================================

    #[test]
    fn actor_with_template_factory() {
        let tag = Tag {
            sid: 1,
            pcrf: None,
            ctg: 0x414354,
            cno: 1,
        };
        
        let result = Actor::with_template(tag.clone());
        assert!(result.is_ok());
        
        let actor = result.unwrap();
        assert!(actor.tag_tmpl.is_some());
    }

    #[test]
    fn actor_init_from_template() {
        let mut a = Actor::new();
        let tag = Tag {
            sid: 2,
            pcrf: None,
            ctg: 0x414354,
            cno: 2,
        };
        
        let result = a.init_from_template(&tag);
        assert!(result.is_ok());
        assert!(a.tag_tmpl.is_some());
        assert!(a.is_life_dirty());
    }

    #[test]
    fn actor_init_from_template_invalid() {
        let mut a = Actor::new();
        let invalid_tag = Tag {
            sid: -999,  // Invalid SID (not KSID_INVALID)
            pcrf: None,
            ctg: 0,
            cno: 0,
        };
        
        let result = a.init_from_template(&invalid_tag);
        assert!(result.is_err());
    }

    #[test]
    fn actor_create_groups() {
        let mut a = Actor::new();
        
        // Initially no groups
        assert!(a.pggaev.is_none());
        assert!(a.pglrpt.is_none());
        assert!(a.pglsmm.is_none());
        
        let result = a.create_groups();
        assert!(result.is_ok());
        
        // After creation, groups exist
        assert!(a.pggaev.is_some());
        assert!(a.pglrpt.is_some());
        assert!(a.pglsmm.is_some());
    }

    #[test]
    fn actor_create_groups_idempotent() {
        let mut a = Actor::new();
        
        // Create groups twice—should be safe
        assert!(a.create_groups().is_ok());
        let first_count = (a.pggaev.is_some() as i32)
            + (a.pglrpt.is_some() as i32)
            + (a.pglsmm.is_some() as i32);
        
        assert!(a.create_groups().is_ok());
        let second_count = (a.pggaev.is_some() as i32)
            + (a.pglrpt.is_some() as i32)
            + (a.pglsmm.is_some() as i32);
        
        assert_eq!(first_count, second_count);
        assert_eq!(second_count, 3);
    }

    #[test]
    fn actor_init_state() {
        let mut a = Actor::new();
        
        // Modify state arbitrarily
        a.nfrm_cur = 500;
        a.f_on_stage = true;
        a.f_frozen = true;
        a.anid_cur = 99;
        
        // Initialize—should reset to clean state
        a.init_state();
        
        assert_eq!(a.nfrm_cur, KNFRM_INVALID);
        assert_eq!(a.nfrm_last, KLW_MIN);
        assert_eq!(a.nfrm_first, KNFRM_INVALID);
        assert!(!a.f_on_stage);
        assert!(!a.f_frozen);
        assert!(a.f_life_dirty);
        assert_eq!(a.anid_cur, 0);
        assert_eq!(a.celn_cur, 0);
    }

    #[test]
    fn actor_init_xfrm() {
        let mut a = Actor::new();
        
        // Set transformation to non-identity state
        a.xfrm.xa_path = 45.0;
        a.xfrm.ya_path = 90.0;
        a.xfrm.za_path = 180.0;
        a.xfrm.r_scale_step = 2.5;
        
        // Initialize—should reset to identity and clear angles
        a.init_xfrm();
        
        assert_eq!(a.xfrm.xa_path, 0.0);
        assert_eq!(a.xfrm.ya_path, 0.0);
        assert_eq!(a.xfrm.za_path, 0.0);
        assert_eq!(a.xfrm.r_scale_step, 1.0);
        assert!(!a.f_use_bmat34_cur);
    }

    #[test]
    fn actor_init_xfrm_rot() {
        let mut a = Actor::new();
        
        let bmat = Bmat34::identity();
        a.init_xfrm_rot(bmat.clone());
        
        // Angles should be zeroed
        assert_eq!(a.xfrm.xa_path, 0.0);
        assert_eq!(a.xfrm.ya_path, 0.0);
        assert_eq!(a.xfrm.za_path, 0.0);
    }

    #[test]
    fn actor_get_new_origin() {
        let mut a = Actor::new();
        let origin = Xyz::new(10.0, 20.0, 30.0);
        a.dxyz_full_rte = origin;
        
        let result = a.get_new_origin();
        assert_eq!(result, origin);
    }

    #[test]
    fn actor_set_state_rewound() {
        let mut a = Actor::new();
        
        // Set to non-rewound state
        a.nfrm_cur = 500;
        a.nfrm_first = 10;
        a.nfrm_last = 1000;
        a.iaev_cur = 50;
        a.f_life_dirty = false;
        
        // Rewind—should reset to beginning
        a.set_state_rewound();
        
        assert_eq!(a.nfrm_cur, KNFRM_INVALID);
        assert_eq!(a.nfrm_first, KNFRM_INVALID);
        assert_eq!(a.nfrm_last, KLW_MIN);
        assert_eq!(a.iaev_cur, 0);
        assert!(a.f_life_dirty);
    }

    #[test]
    fn actor_full_initialization() {
        let mut a = Actor::new();
        let tag = Tag {
            sid: 3,
            pcrf: None,
            ctg: 0x414354,
            cno: 3,
        };
        
        let result = a.initialize(tag);
        assert!(result.is_ok());
        
        // After full init, should have groups and valid state
        assert!(a.pggaev.is_some());
        assert!(a.pglrpt.is_some());
        assert!(a.tag_tmpl.is_some());
        assert!(a.f_life_dirty);
    }

    #[test]
    fn actor_is_initialized() {
        let mut a = Actor::new();
        
        // Not initialized yet
        assert!(!a.is_initialized());
        
        // After full initialization
        let tag = Tag {
            sid: 4,
            pcrf: None,
            ctg: 0x414354,
            cno: 4,
        };
        
        let _ = a.initialize(tag);
        assert!(a.is_initialized());
    }

    #[test]
    fn bmat34_identity() {
        let bmat = Bmat34::identity();
        // Identity matrix should have 1s on diagonal, 0s elsewhere
        let expected = [
            1.0, 0.0, 0.0, 0.0,
            0.0, 1.0, 0.0, 0.0,
            0.0, 0.0, 1.0, 0.0,
        ];
        
        assert_eq!(bmat._data, expected);
    }

    // ========================================
    // Route Management Tests
    // ========================================

    #[test]
    fn actor_add_route_point() {
        let mut a = Actor::new();
        let rpt = Rpt {
            xyz: Xyz { dxr: 1.0, dyr: 2.0, dzr: 3.0 },
            dwr: 1.5,
        };
        let result = a.add_route_point(rpt);
        assert!(result.is_ok());
        // After adding route point, groups should be created and vector contain entry
        assert!(a.pglrpt.is_some());
        let len = a.pglrpt.as_ref().unwrap().borrow().items.len();
        assert_eq!(len, 1);
    }

    #[test]
    fn actor_clear_route() {
        let mut a = Actor::new();
        a.create_groups().expect("Create groups");
        assert!(a.pglrpt.is_some());
        // populate some points
        a.add_route_point(Rpt { xyz: Xyz::zero(), dwr: 0.0 }).unwrap();
        assert_eq!(a.pglrpt.as_ref().unwrap().borrow().items.len(), 1);
        
        a.clear_route();
        assert!(a.pglrpt.is_none());
        assert_eq!(a.rtel_cur, Rtel::default());
    }

    #[test]
    fn actor_move_along_route_without_route_fails() {
        let mut a = Actor::new();
        let result = a.move_along_route(1.5);
        assert!(result.is_err());
        assert_eq!(result.unwrap_err(), "No route defined");
    }

    #[test]
    fn actor_move_along_route_with_route() {
        let mut a = Actor::new();
        a.create_groups().expect("Create groups");
        let result = a.move_along_route(2.5);
        assert!(result.is_ok());
        assert_eq!(a.dwr_step, 2.5);
        // Offset should advance
        assert!(a.rtel_cur.dwr_offset > 0.0);
    }

    #[test]
    fn actor_route_location() {
        let mut a = Actor::new();
        a.xyz_cur = Xyz { dxr: 10.0, dyr: 20.0, dzr: 30.0 };
        let (_rtel, xyz) = a.route_location();
        assert_eq!(xyz.dxr, 10.0);
        assert_eq!(xyz.dyr, 20.0);
        assert_eq!(xyz.dzr, 30.0);
    }

    // ========================================
    // Event Management Tests
    // ========================================

    #[test]
    fn actor_add_event() {
        let mut a = Actor::new();
        let aev = Aev {
            aet: 1,
            nfrm: 20,
            rtel: Rtel::default(),
        };
        let result = a.add_event(aev);
        assert!(result.is_ok());
        // Timeline should be updated
        assert_eq!(a.nfrm_first, 20);
        assert_eq!(a.nfrm_last, 20);
        // container should hold the event
        assert_eq!(a.pggaev.as_ref().unwrap().borrow().events.len(), 1);
    }

    #[test]
    fn actor_add_event_updates_timeline() {
        let mut a = Actor::new();
        
        let aev1 = Aev { aet: 1, nfrm: 10, rtel: Rtel::default() };
        let aev2 = Aev { aet: 2, nfrm: 30, rtel: Rtel::default() };
        
        a.add_event(aev1).expect("Add first event");
        a.add_event(aev2).expect("Add second event");
        
        assert_eq!(a.nfrm_first, 10);
        assert_eq!(a.nfrm_last, 30);
        assert!(a.f_life_dirty);
        assert_eq!(a.pggaev.as_ref().unwrap().borrow().events.len(), 2);
    }

    #[test]
    fn actor_remove_event_without_events_fails() {
        let mut a = Actor::new();
        let result = a.remove_event(0);
        assert!(result.is_err());
        assert_eq!(result.unwrap_err(), "No events to remove");
    }

    #[test]
    fn actor_remove_event_with_events() {
        let mut a = Actor::new();
        a.create_groups().expect("Create groups");
        let aev = Aev { aet: 1, nfrm: 10, rtel: Rtel::default() };
        a.add_event(aev).expect("Add event");
        assert_eq!(a.pggaev.as_ref().unwrap().borrow().events.len(), 1);
        let result = a.remove_event(0);
        assert!(result.is_ok());
        assert!(a.f_life_dirty);
        assert_eq!(a.pggaev.as_ref().unwrap().borrow().events.len(), 0);
    }

    #[test]
    fn actor_clear_events() {
        let mut a = Actor::new();
        a.create_groups().expect("Create groups");
        
        let aev = Aev { aet: 1, nfrm: 10, rtel: Rtel::default() };
        a.add_event(aev).expect("Add event");
        
        assert!(a.pggaev.is_some());
        assert_eq!(a.pggaev.as_ref().unwrap().borrow().events.len(), 1);
        a.clear_events();
        
        assert!(a.pggaev.is_none());
        assert_eq!(a.nfrm_first, KNFRM_INVALID);
        assert_eq!(a.nfrm_last, KLW_MIN);
    }

    #[test]
    fn actor_find_event_after_no_events() {
        let mut a = Actor::new();
        let result = a.find_event_after(15);
        assert!(result.is_none());
    }

    #[test]
    fn actor_find_event_after_with_events() {
        let mut a = Actor::new();
        a.create_groups().expect("Create groups");
        
        let aev = Aev { aet: 1, nfrm: 20, rtel: Rtel::default() };
        a.add_event(aev).expect("Add event");
        
        // Should find event after frame 15 and return index 0
        assert_eq!(a.find_event_after(15), Some(0));
        // Searching for later frame should return None
        assert_eq!(a.find_event_after(25), None);
    }

    #[test]
    fn actor_compute_lifetime() {
        let mut a = Actor::new();
        a.create_groups().expect("Create groups");
        a.f_life_dirty = true;
        a.add_event(Aev { aet: 1, nfrm: 5, rtel: Rtel::default() }).unwrap();
        a.add_event(Aev { aet: 1, nfrm: 15, rtel: Rtel::default() }).unwrap();
        
        let result = a.compute_lifetime();
        assert!(result.is_ok());
        assert!(!a.f_life_dirty);
        assert_eq!(a.nfrm_first, 5);
        assert_eq!(a.nfrm_last, 15);
    }

    // ========================================
    // Sound-/Motion-Match Tests
    // ========================================

    #[test]
    fn actor_add_sound_motion() {
        let mut a = Actor::new();
        let smm = Smm { aev: Aev { aet: 1, nfrm: 5, rtel: Rtel::default() } };
        let res = a.add_sound_motion(smm);
        assert!(res.is_ok());
        assert!(a.pglsmm.is_some());
        assert_eq!(a.pglsmm.as_ref().unwrap().borrow().items.len(), 1);
    }

    #[test]
    fn actor_clear_sound_motions() {
        let mut a = Actor::new();
        a.create_groups().expect("Create groups");
        assert!(a.pglsmm.is_some());
        a.add_sound_motion(Smm { aev: Aev { aet: 1, nfrm: 5, rtel: Rtel::default() } }).unwrap();
        assert_eq!(a.pglsmm.as_ref().unwrap().borrow().items.len(), 1);
        a.clear_sound_motions();
        assert!(a.pglsmm.is_none());
        assert!(a.f_life_dirty);
    }

    // ========================================
    // Serialization Tests
    // ========================================

    #[test]
    fn actor_serialization_roundtrip() {
        let mut a = Actor::new();
        a.set_arid(123);
        a.set_on_stage(true);
        a.nfrm_first = 0;
        a.nfrm_last = 10;
        a.nfrm_cur = 5;
        // set a few additional state bits
        a.anid_cur = 7;
        a.ccel_cur = 2;
        a.dxyz_full_rte = Xyz::new(9.0, 9.0, 9.0);
        a.xfrm.xa_path = 45.0;
        a.add_route_point(Rpt { xyz: Xyz::new(1.0,2.0,3.0), dwr: 2.0 }).unwrap();
        a.add_event(Aev { aet: 1, nfrm: 3, rtel: Rtel::default() }).unwrap();
        a.add_sound_motion(Smm { aev: Aev { aet: 2, nfrm: 4, rtel: Rtel::default() } }).unwrap();

        let mut file = std::env::temp_dir();
        file.push("actor.json");
        a.save_to_file(&file).expect("save should succeed");

        let b = Actor::load_from_file(&file).expect("load should succeed");
        assert_eq!(b.arid(), 123);
        assert!(b.is_on_stage());
        assert_eq!(b.nfrm_cur(), 5);
        assert_eq!(b.anid_cur, 7);
        assert_eq!(b.ccel_cur, 2);
        assert_eq!(b.dxyz_full_rte, Xyz::new(9.0, 9.0, 9.0));
        assert_eq!(b.xfrm.xa_path, 45.0);
        assert!(b.has_route());
        assert!(b.has_events());
        assert!(b.has_sound_motions());
        // verify containers round-tripped
        assert_eq!(b.pglrpt.as_ref().unwrap().borrow().items.len(), 1);
        assert_eq!(b.pggaev.as_ref().unwrap().borrow().events.len(), 1);
        assert_eq!(b.pglsmm.as_ref().unwrap().borrow().items.len(), 1);
    }

    // ========================================
    // Binary Serialization Tests
    // ========================================

    #[test]
    fn actor_binary_serialization_roundtrip() {
        let mut a = Actor::new();
        a.set_arid(321);
        a.nfrm_first = 5;
        a.nfrm_last = 15;
        a.nfrm_cur = 10;
        a.add_route_point(Rpt { xyz: Xyz::new(2.0,4.0,6.0), dwr: 1.0 }).unwrap();
        a.add_event(Aev { aet: 2, nfrm: 8, rtel: Rtel::default() }).unwrap();

        let mut file = std::env::temp_dir();
        file.push("actor.bin");
        a.save_to_binary(&file).expect("binary save to succeed");

        // ensure file size smaller than raw JSON
        let compressed_sz = std::fs::metadata(&file).unwrap().len();
        let raw = serde_json::to_vec(&a.snapshot()).unwrap();
        assert!(compressed_sz < raw.len() as u64);

        let b = Actor::load_from_binary(&file).expect("binary load should succeed");
        assert_eq!(b.arid(), 321);
        assert_eq!(b.nfrm_cur(), 10);
        assert!(b.has_route());
        assert!(b.has_events());
        assert_eq!(b.pglrpt.as_ref().unwrap().borrow().items[0].xyz.dxr, 2.0);
        assert_eq!(b.pggaev.as_ref().unwrap().borrow().events[0].nfrm, 8);
    }

    // ========================================
    // Frame Animation & Playback Tests
    // ========================================

    #[test]
    fn actor_goto_frame() {
        let mut a = Actor::new();
        a.nfrm_first = 0;
        a.nfrm_last = 100;
        
        let result = a.goto_frame(50);
        assert!(result.is_ok());
        assert_eq!(a.nfrm_cur, 50);
    }

    #[test]
    fn actor_goto_frame_out_of_range_before() {
        let mut a = Actor::new();
        a.nfrm_first = 10;
        a.nfrm_last = 100;
        
        let result = a.goto_frame(5); // Before first frame
        assert!(result.is_err());
    }

    #[test]
    fn actor_goto_frame_out_of_range_after() {
        let mut a = Actor::new();
        a.nfrm_first = 10;
        a.nfrm_last = 100;
        
        let result = a.goto_frame(150); // After last frame
        assert!(result.is_err());
    }

    #[test]
    fn actor_next_frame() {
        let mut a = Actor::new();
        a.nfrm_first = 0;
        a.nfrm_last = 100;
        a.nfrm_cur = 25;
        
        let result = a.next_frame();
        assert!(result.is_ok());
        assert_eq!(a.nfrm_cur, 26);
    }

    #[test]
    fn actor_rewind() {
        let mut a = Actor::new();
        a.nfrm_first = 10;
        a.nfrm_cur = 50;
        
        a.rewind();
        assert_eq!(a.nfrm_cur, 10);
    }

    #[test]
    fn actor_is_playback_ready() {
        let mut a = Actor::new();
        a.nfrm_first = 0;
        a.nfrm_last = 100;
        a.f_life_dirty = false;
        a.create_groups().expect("Create groups");
        
        assert!(a.is_playback_ready());
    }

    #[test]
    fn actor_is_playback_not_ready_when_dirty() {
        let mut a = Actor::new();
        a.nfrm_first = 0;
        a.nfrm_last = 100;
        a.f_life_dirty = true; // Dirty!
        a.create_groups().expect("Create groups");
        
        assert!(!a.is_playback_ready());
    }

    #[test]
    fn actor_playback_progress() {
        let mut a = Actor::new();
        a.nfrm_first = 0;
        a.nfrm_last = 100;
        a.nfrm_cur = 50;
        
        let progress = a.playback_progress();
        assert!((progress - 0.5).abs() < 0.001);
    }

    #[test]
    fn actor_playback_progress_at_start() {
        let mut a = Actor::new();
        a.nfrm_first = 10;
        a.nfrm_last = 100;
        a.nfrm_cur = 10;
        
        let progress = a.playback_progress();
        assert!((progress - 0.0).abs() < 0.001);
    }

    #[test]
    fn actor_set_action() {
        let mut a = Actor::new();
        let tag = Tag { sid: 1, pcrf: None, ctg: 0x414354, cno: 1 };
        
        a.init_from_template(&tag).expect("Init template");
        
        let result = a.set_action(100, 5);
        assert!(result.is_ok());
        assert_eq!(a.anid_cur, 100);
        assert_eq!(a.celn_cur, 5);
    }

    #[test]
    fn actor_set_action_without_template_fails() {
        let mut a = Actor::new();
        let result = a.set_action(100, 5);
        assert!(result.is_err());
        assert_eq!(result.unwrap_err(), "No template assigned");
    }

    #[test]
    fn actor_add_on_stage() {
        let mut a = Actor::new();
        let tag = Tag { sid: 1, pcrf: None, ctg: 0x414354, cno: 1 };
        
        a.initialize(tag).expect("Initialize");
        
        let result = a.add_on_stage();
        assert!(result.is_ok());
        assert!(a.is_on_stage());
    }

    #[test]
    fn actor_remove_from_stage() {
        let mut a = Actor::new();
        a.f_on_stage = true;
        
        let result = a.remove_from_stage();
        assert!(result.is_ok());
        assert!(!a.is_on_stage());
    }

    // ========================================
    // Scene Integration Tests
    // ========================================

    #[test]
    fn scene_add_and_remove_actor() {
        let scene = Rc::new(RefCell::new(Scen::new()));
        let actor = Actor::new().into_rc();
        actor.borrow_mut().set_arid(77);
        Scen::add_actor(&scene, Rc::clone(&actor));
        assert_eq!(scene.borrow().actor_count(), 1);
        assert!(actor.borrow().has_scene());
        assert_eq!(scene.borrow().actor_ids(), vec![77]);

        let removed = scene.borrow_mut().remove_actor(0).expect("should remove");
        assert_eq!(removed.borrow().arid(), 77);
        assert_eq!(scene.borrow().actor_count(), 0);
    }

    #[test]
    fn scene_actor_weak_reference_drops() {
        let scene = Rc::new(RefCell::new(Scen::new()));
        let actor = Actor::new().into_rc();
        Scen::add_actor(&scene, Rc::clone(&actor));
        assert!(actor.borrow().has_scene());
        // drop strong ref held by the scene by removing
        let _ = scene.borrow_mut().remove_actor(0);
        // actor still exists because `actor` variable holds it
        assert!(actor.borrow().has_scene());
        // now drop variable
        drop(actor);
        // can't easily check weak pointer here
    }

    #[test]
    fn scene_find_actor_by_id() {
        let scene = Rc::new(RefCell::new(Scen::new()));
        let a1 = Actor::new().into_rc();
        a1.borrow_mut().set_arid(101);
        let a2 = Actor::new().into_rc();
        a2.borrow_mut().set_arid(202);
        Scen::add_actor(&scene, Rc::clone(&a1));
        Scen::add_actor(&scene, Rc::clone(&a2));

        let found = scene.borrow().find_actor_by_id(202);
        assert!(found.is_some());
        assert_eq!(found.unwrap().borrow().arid(), 202);
        assert!(scene.borrow().find_actor_by_id(999).is_none());
    }

    #[test]
    fn scene_index_and_remove_methods() {
        let scene = Rc::new(RefCell::new(Scen::new()));
        let a1 = Actor::new().into_rc();
        a1.borrow_mut().set_arid(11);
        let a2 = Actor::new().into_rc();
        a2.borrow_mut().set_arid(22);
        let a3 = Actor::new().into_rc();
        a3.borrow_mut().set_arid(33);
        Scen::add_actor(&scene, Rc::clone(&a1));
        Scen::add_actor(&scene, Rc::clone(&a2));
        Scen::add_actor(&scene, Rc::clone(&a3));

        assert_eq!(scene.borrow().find_actor_index(11), Some(0));
        assert_eq!(scene.borrow().find_actor_index(22), Some(1));
        assert_eq!(scene.borrow().find_actor_index(33), Some(2));
        assert_eq!(scene.borrow().find_actor_index(99), None);

        let removed = scene.borrow_mut().remove_actor_by_id(22).expect("remove 22");
        assert_eq!(removed.borrow().arid(), 22);
        assert!(scene.borrow().find_actor_by_id(22).is_none());
        assert_eq!(scene.borrow().find_actor_index(33), Some(1));
        assert!(scene.borrow_mut().remove_actor_by_id(99).is_none());
    }

    #[test]
    fn scene_clear_method() {
        let scene = Rc::new(RefCell::new(Scen::new()));
        Scen::add_actor(&scene, Actor::new().into_rc());
        Scen::add_actor(&scene, Actor::new().into_rc());
        assert!(scene.borrow().actor_count() >= 2);
        scene.borrow_mut().clear();
        assert_eq!(scene.borrow().actor_count(), 0);
    }

    #[test]
    fn scene_default_and_iterators() {
        let scene: Scen = Default::default();
        assert_eq!(scene.actor_count(), 0);
        assert_eq!(scene.name(), "");
        assert!(scene.timestamp.is_none());
        // iterators over empty scene
        assert_eq!(scene.iter().count(), 0);

        let scene_rc = Rc::new(RefCell::new(Scen::new()));
        let a = Actor::new().into_rc();
        a.borrow_mut().set_arid(1);
        Scen::add_actor(&scene_rc, Rc::clone(&a));
        assert_eq!(scene_rc.borrow().iter().count(), 1);
        // mutate through iter_mut: increment arid
        for actor_rc in scene_rc.borrow_mut().iter_mut() {
            actor_rc.borrow_mut().arid += 100;
        }
        assert_eq!(scene_rc.borrow().find_actor_by_id(101).is_some(), true);

        // add second actor and mark only that one on stage
        let b = Actor::new().into_rc();
        b.borrow_mut().set_arid(2);
        b.borrow_mut().set_on_stage(true);
        Scen::add_actor(&scene_rc, Rc::clone(&b));

        // iter_ids example
        let ids: Vec<i32> = scene_rc.borrow().iter_ids().collect();
        assert_eq!(ids, vec![101, 2]);

        // on_stage iterators
        let onstage: Vec<i32> = scene_rc.borrow().iter_on_stage()
            .map(|a| a.borrow().arid)
            .collect();
        assert_eq!(onstage, vec![2]);

        // mut on stage: remove on-stage flag
        for actor_ref in scene_rc.borrow_mut().iter_mut_on_stage() {
            actor_ref.borrow_mut().set_on_stage(false);
        }
        assert!(scene_rc.borrow().iter_on_stage().next().is_none());
    }

    #[test]
    fn scene_metadata_helpers() {
        let mut scene = Scen::new();
        assert_eq!(scene.name(), "");
        scene.set_name("Label");
        assert_eq!(scene.name(), "Label");
        scene.clear_name();
        assert_eq!(scene.name(), "");

        assert!(scene.timestamp.is_none());
        scene.update_timestamp();
        assert!(scene.timestamp.is_some());
        let first_ts = scene.timestamp;
        scene.update_timestamp();
        assert!(scene.timestamp.unwrap() >= first_ts.unwrap());

        scene.set_name("X");
        scene.clear_metadata();
        assert_eq!(scene.name(), "");
        assert!(scene.timestamp.is_none());
    }

    #[test]
    fn scene_serialization_roundtrip() {
        let scene = Rc::new(RefCell::new(Scen::new()));
        scene.borrow_mut().set_name("MyScene");
        let a1 = Actor::new().into_rc();
        a1.borrow_mut().set_arid(5);
        a1.borrow_mut().nfrm_cur = 123;
        let a2 = Actor::new().into_rc();
        a2.borrow_mut().set_arid(6);
        a2.borrow_mut().set_on_stage(true);

        Scen::add_actor(&scene, Rc::clone(&a1));
        Scen::add_actor(&scene, Rc::clone(&a2));

        let mut file = std::env::temp_dir();
        file.push("scene.json");
        scene.borrow().save_to_file(&file).expect("save scene");

        let loaded = Scen::load_from_file(&file).expect("load scene");
        assert_eq!(loaded.borrow().actor_count(), 2);
        assert_eq!(loaded.borrow().name(), "MyScene");
        assert_eq!(loaded.borrow().summary(), "Scene { name: 'MyScene', actors: 2 }");
        assert!(loaded.borrow().timestamp.is_some());
        let loaded_a1 = loaded.borrow().find_actor_by_id(5).unwrap();
        assert_eq!(loaded_a1.borrow().nfrm_cur, 123);
        let loaded_a2 = loaded.borrow().find_actor_by_id(6).unwrap();
        assert!(loaded_a2.borrow().is_on_stage());
    }

    #[test]
    fn scene_binary_serialization_roundtrip() {
        let scene = Rc::new(RefCell::new(Scen::new()));
        scene.borrow_mut().set_name("BinScene");
        let a = Actor::new().into_rc();
        a.borrow_mut().set_arid(9);
        a.borrow_mut().add_event(Aev { aet: 1, nfrm: 7, rtel: Rtel::default() }).unwrap();
        Scen::add_actor(&scene, Rc::clone(&a));

        let mut file = std::env::temp_dir();
        file.push("scene.bin");
        scene.borrow().save_to_binary(&file).expect("save bin");

        let compressed_sz = std::fs::metadata(&file).unwrap().len();
        // create raw json for size comparison
        let raw = serde_json::to_vec(&scene.borrow().snapshot()).unwrap();
        assert!(compressed_sz < raw.len() as u64);

        let loaded = Scen::load_from_binary(&file).expect("load bin scene");
        assert_eq!(loaded.borrow().actor_count(), 1);
        assert_eq!(loaded.borrow().name(), "BinScene");
        assert_eq!(loaded.borrow().summary(), "Scene { name: 'BinScene', actors: 1 }");
        assert!(loaded.borrow().timestamp.is_some());
        let loaded_a = loaded.borrow().find_actor_by_id(9).unwrap();
        assert!(loaded_a.borrow().has_events());
    }
}
