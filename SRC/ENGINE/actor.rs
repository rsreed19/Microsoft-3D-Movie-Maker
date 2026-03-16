/* Copyright (c) Microsoft Corporation.
   Licensed under the MIT License. */

/***************************************************************************
	Actor Engine

	Primary Author : *****
	Review Status: Reviewed
	
	Actors contain:
	1. A path, pglrpt, which is a gl of route points, the nodes of the path.
	2. An event list, pggaev, which is a list of variable size events
		occurring on or between nodes on the path.
	3. A motion match list of sounds applicable during the current action.	
	4. State variables	
	
	See Movie.doc for a detailed description of the functionality.

	Routes consists of one or more subroutes which can be separately
	translated, deleted, etc.  
	
	This is a *where* based model of editing.  Events occur at specified
	locations along the path.  The path is linear between nodes.  Each
	node represents the point at which the actor was located in the original
	path recording session.  It is not redefined on resizing or motion fill.
	Instead, the event list is edited.  The mouse input is however, smoothed
	in movie before actor is called.

	The one exception to events being executed based on location is the
	aetAdd event, which is executed at its specified time.
	Due to motion fill inheriting the static or non-static path property,
	note that it is (no longer) possible for motion fill to cause an
	actor to not reach the end of a subroute.

	Misc comments:

	Actors begin each subroute with the	default costume, reimposed
	automatically by the code at every new subroute.	Any
	initialization events are then CHANGE events, post applied via
	events in the event stream.	When a new subroute is created, the
	new initialization events are copied from the previous subroute, 
	if one exists, and from the following subroute if no previous subroute 
	exists.

	Subroutes can be pushed in time by record, rerecord, & sooner/later.
	An actor is represented at at most one location at any given time.

	All events located <= _rtelCur on the path are executed at the end
	of any given frame. (See FGotoFrame()). 

	Each subroute has an aetAdd event as its first event in the event list.

	Rotation transformations are absolute, not cumulative. The transformation
	effective at the current frame is stored in _xfrm.  There are now two
	fundamentally different types of rotation.  The aetRotF represent forward
	rotation and have path orientation applied concurrently.  The aetRotH 
	apply to static segments only and do not have path orientation post
	applied.  _xfrm represents both, and _fUseBmat34 flags (for each frame)
	which transformation is to be applied when the body is positioned.
	The aetRotH events take precedence over aetRotF events if both exist in the
	same frame. This is necessary to allow the aetRotF events to control future
	path rotation while still allowing single frame orientation.  The aetRotF
	events nuke the aetRotH events, however, in order to allow the user to 
	visibly see the forward rotation currently being applied. 

	Costume changes are per body part set.	

	Freeze inhibits cel advancement. 
	Step size events control floating as well as cel advancement in place.
	Each subpath is terminated with a step=0 and a freeze event.

	Each actor is visible (not hidden, though possibly out of view) between
	aetAdd and aetRem events.

	The stretch events, aetPull, do not alter step size.  Uniform stretching,
	aetSize events, do.

	Move events are used to translate the path forward of the event by the
	delta-xyz value in the event.  These are therefore cumulative, so that
	(unlike rotations), a move at frame 50 followed by a move at frame 20
	will result in frame 50 -to- end-of-subroute being translated by the sum
	of the translations at frames 20 and 50.  Tweak events do not translate
	the path, but instead change the current display location only.
	
	This code carefully maintains wysiwyg.  There are two parts to this.
	One part is the maintenance of exact location, so that if a recorded
	actor follows a specific path (eg, through rather than into doorways)
	that path is retained exactly.  A second part is that by <calculating>
	exact locations (unaltered by numerical roundoff), a carefully edited
	and synchronized actor will not end up one frame off in time on replay.
	Both were considered high priority be design.

	Actors currently proceed to the end of their path, taking a potentially
	partial step at the end.  As a result, to maintain wysiwyg, actors
	display at the location of aetActn and aetStep events.  
	NOTE: This UI decision probably added more complexity to the
	code than it gained in UI functionality.  Had actors always
	displayed only at full step increments, these scenarios would not
	include wysiwyg issues.

	Frame numbers are stored with the events, but are not guaranteed to be 
	correct for frame numbers larger than current frame _nfrmCur. 
	FComputeLifetime() guarantees these for all frames, but FComputeLifetime()
	can fail -> the code should not rely on future nfrm values.

	The route is translated by _dxyzFullRte in class ACTR.
	Each subroute is additionally translated by _dxyzSubRte.
	_dxyzRte combines the overall actor translation for efficiency only.
																								
***************************************************************************/

// Idiomatic Rust translation of the C++ `ACTR` constructor.

pub const ARID_NIL: i32 = -1;
pub const KNFRM_INVALID: i32 = KLW_MAX;

// Actor event BOM constants (from INC/ACTOR.H)
pub const KBOM_AET: u32 = 0xc0000000;
pub const KBOM_AEV: u32 = 0xff000000;
pub const KBOM_AEVPULL: u32 = 0xfc000000;
// `KBOM_AEVADD` is `0xffc00000 | (kbomBmat34 >> 10)` in C++.
// We use the base form here; if Bmat34 is available, update accordingly.
pub const KBOM_AEVADD: u32 = 0xffc00000;

/// Minimal types to model C++ pointers used in `ACTR`.
use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::io::Write;

use super::tagman::Tag;
use super::tmpl::Tmpl;
use super::body::Body;
use super::scene::Scen;

use bitflags::bitflags;

// compression utilities for binary serialization
use flate2::{write::GzEncoder, read::GzDecoder, Compression};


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

/// Actor Event Type (AET) — matches C++ `enum AET` in `INC/ACTOR.H`.
///
/// This is used in `Aev` to describe which variable payload is stored in the
/// event list.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Aet {
    Add = 0,    // Add Actor onstage: aevadd - internal (no api)
    Actn = 1,   // Animate Actor
    Cost = 2,   // Set Costume
    RotF = 3,   // Transform Actor rotate (forward)
    Pull = 4,   // Transform Actor Pull
    Size = 5,   // Transform Actor size uniformly
    Snd = 6,    // Play a sound
    Move = 7,   // Translate the path at this point
    Freeze = 8, // Freeze (or Un) Actor
    Tweak = 9,  // Path tweak
    Step = 10,  // Force step size (e.g., float, wait)
    Rem = 11,   // Remove an actor from the stage
    RotH = 12,  // Single frame rotation
    Lim = 13,   // Limit marker
}

bitflags! {
    /// Actor Event Type flags (FAET) — maps to C++ `faet*` bitflags.
    ///
    /// Each flag corresponds to an `Aet` value, where `faetX = 1 << aetX`.
    pub struct Faet: u32 {
        const NIL   = 0;
        const ADD   = 1 << (Aet::Add as u32);
        const ACTN  = 1 << (Aet::Actn as u32);
        const COST  = 1 << (Aet::Cost as u32);
        const ROTF  = 1 << (Aet::RotF as u32);
        const PULL  = 1 << (Aet::Pull as u32);
        const SIZE  = 1 << (Aet::Size as u32);
        const SND   = 1 << (Aet::Snd as u32);
        const MOVE  = 1 << (Aet::Move as u32);
        const FREEZE= 1 << (Aet::Freeze as u32);
        const TWEAK = 1 << (Aet::Tweak as u32);
        const STEP  = 1 << (Aet::Step as u32);
        const REM   = 1 << (Aet::Rem as u32);
        const ROTH  = 1 << (Aet::RotH as u32);
        const LIM   = 1 << (Aet::Lim as u32);
    }
}

impl Default for Aet {
    fn default() -> Self {
        Aet::Add
    }
}

impl From<Aet> for i32 {
    fn from(aet: Aet) -> Self {
        aet as i32
    }
}

impl std::convert::TryFrom<i32> for Aet {
    type Error = i32;

    fn try_from(value: i32) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Aet::Add),
            1 => Ok(Aet::Actn),
            2 => Ok(Aet::Cost),
            3 => Ok(Aet::RotF),
            4 => Ok(Aet::Pull),
            5 => Ok(Aet::Size),
            6 => Ok(Aet::Snd),
            7 => Ok(Aet::Move),
            8 => Ok(Aet::Freeze),
            9 => Ok(Aet::Tweak),
            10 => Ok(Aet::Step),
            11 => Ok(Aet::Rem),
            12 => Ok(Aet::RotH),
            13 => Ok(Aet::Lim),
            other => Err(other),
        }
    }
}

/// Actor Event (AEV) — fixed part of an event record in the GG.
/// From INC/ACTOR.H: struct AEV.
/// Variable data follows this in the GG.
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct Aev {
    pub aet: Aet,       // Actor Event Type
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
    pub aevsnd: Aevsnd,
}

/// Sound data that follows an AEV in the original C++ (AEVSND).
///
/// This mirrors the `AEVSND` struct from `INC/ACTOR.H`.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Aevsnd {
    pub f_loop: bool,   // loop count
    pub f_queue: bool,  // queued sound
    pub vlm: i32,       // volume
    pub celn: i32,      // motion match : ivNil if not
    pub sty: i32,       // sound type
    pub f_no_sound: bool, // no sound
    pub chid: Chid,      // user sound requires chid
    pub tag: Tag,
}

impl Default for Aevsnd {
    fn default() -> Self {
        Self {
            f_loop: false,
            f_queue: false,
            vlm: 0,
            celn: -1, // smmNil
            sty: 0,
            f_no_sound: false,
            chid: 0,
            tag: Tag::invalid(),
        }
    }
}


// #[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
// pub struct Bmat34 {
//     // br_matrix34 is a 3x4 transformation matrix from Brender.
//     // For now, keep as an opaque wrapper.
//     // In production, could use nalgebra::Matrix3x4 or similar,
//     // or bind to Brender's br_matrix34 via FFI.
//     _data: [f32; 12],
// }

// impl Bmat34 {
//     /// Create an identity matrix (no rotation/scale, zero translation).
//     pub fn identity() -> Self {
//         Self {
//             _data: [
//                 1.0, 0.0, 0.0, 0.0,  // row 0: 1 0 0 | 0
//                 0.0, 1.0, 0.0, 0.0,  // row 1: 0 1 0 | 0
//                 0.0, 0.0, 1.0, 0.0,  // row 2: 0 0 1 | 0
//             ],
//         }
//     }
// }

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

/// Add event variable payload (from INC/ACTOR.H: struct AEVADD).
/// Stored in the variable portion of an AEV record for Aet::Add events.
#[derive(Debug, Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
pub struct AevAdd {
    pub dxr: f32,  // Translation in x for this subroute
    pub dyr: f32,  // Translation in y for this subroute
    pub dzr: f32,  // Translation in z for this subroute
    pub xa: f32,   // Single point orientation
    pub ya: f32,   // Single point orientation
    pub za: f32,   // Single point orientation
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Xfrm {
    // Transformation state for actor (from INC/ACTOR.H: struct XFRM)
    //pub bmat34_fwd: Bmat34,     // Rotation fwd: path rotation post applied
    #[serde(skip)]
    pub bmat34_fwd: nalgebra::Matrix3x4<f32>,     // Rotation fwd: path rotation post applied
    pub aevpull: AevPull,       // Stretching (pulling) constants
    pub r_scale_step: f32,      // Uniform scaling to be applied to step size
    //pub bmat34_cur: Bmat34,     // Path independent single frame & static rotation
    #[serde(skip)]
    pub bmat34_cur: nalgebra::Matrix3x4<f32>,     // Path independent single frame & static rotation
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

    /// Set the scene this actor belongs to and create its body.
    /// Maps to C++: `void ACTR::SetPscen(SCEN *pscen)`
    pub fn set_pscen(&mut self, pscen: Rc<RefCell<Scen>>) -> Result<(), String> {
        // Ensure we don't reassign to a different scene.
        if let Some(existing_weak) = &self.pscen {
            if let Some(existing) = existing_weak.upgrade() {
                if !Rc::ptr_eq(&existing, &pscen) {
                    return Err("SetPscen logic error".to_string());
                }
                // Scene already set; body must also already exist.
                if self.pbody.is_none() {
                    return Err("Bad body pointer".to_string());
                }
                return Ok(());
            }
        }

        // If we already have a body, this is an error.
        if self.pbody.is_some() {
            return Err("Bad body pointer".to_string());
        }

        self.pscen = Some(Rc::downgrade(&pscen));

        // Create the body parts from the template.
        let body_opt = self
            .ptmpl
            .as_ref()
            .and_then(|tmpl| tmpl.borrow().pbody_create());

        if let Some(body) = body_opt {
            body
                .borrow_mut()
                .set_bwld(pscen.borrow().pmvie().pbwld());
            self.pbody = Some(body);
            Ok(())
        } else {
            Err("Failed to create body".to_string())
        }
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
    /// This helper adds a point at the end of the current route, computing
    /// the distance from the prior point to the new point automatically.
    pub fn add_route_point(&mut self, mut rpt: Rpt) -> Result<(), String> {
        if self.pglrpt.is_none() {
            self.create_groups()?;
        }

        // Determine the prior distance (dwrPrior) from the existing last point.
        // If there is no prior point, this is the start of the route.
        let dwr_prior = if let Some(pgl) = &self.pglrpt {
            let gl = pgl.borrow();
            if let Some(last) = gl.items.last() {
                let dx = rpt.xyz.dxr - last.xyz.dxr;
                let dy = rpt.xyz.dyr - last.xyz.dyr;
                let dz = rpt.xyz.dzr - last.xyz.dzr;
                (dx * dx + dy * dy + dz * dz).sqrt()
            } else {
                R_ZERO
            }
        } else {
            R_ZERO
        };

        // New end-of-route nodes must have dwr == 0 (end-of-subroute)
        rpt.dwr = R_ZERO;

        // Insert at end of route
        self._f_insert_gg_rpt(self.route_point_count() as i32, &mut rpt, dwr_prior)
    }

    /// Return the current number of route points.
    fn route_point_count(&self) -> usize {
        self.pglrpt
            .as_ref()
            .map(|pgl| pgl.borrow().items.len())
            .unwrap_or(0)
    }

    /// Insert a node point *prpt in the route.
    /// Maps to C++: `bool _FInsertGgRpt(long irpt, RPT *prpt, BRS dwrPrior)`
    ///
    /// This mimics the C++ route node insertion logic, keeping distances
    /// between points consistent and protecting against pathological
    /// zero-length segments.
    pub fn _f_insert_gg_rpt(
        &mut self,
        irpt: i32,
        prpt: &mut Rpt,
        dwr_prior: f32,
    ) -> Result<(), String> {
        if self.pglrpt.is_none() {
            self.create_groups()?;
        }

        let pgl = self
            .pglrpt
            .as_ref()
            .expect("Route group should exist");
        let mut gl = pgl.borrow_mut();

        let ivmac = gl.items.len() as i32;
        if irpt < 0 || irpt > ivmac {
            return Err("Invalid route insertion index".to_string());
        }

        // Distance from the previous node to the node after the inserted node.
        // Used to split the segment when inserting in the middle of the route.
        let mut dwr_total = R_ZERO;

        if irpt > 0 {
            let prev_idx = (irpt - 1) as usize;
            let mut prev = gl.items[prev_idx];
            dwr_total = prev.dwr;

            if dwr_total != R_ZERO {
                // Adjust the distance from the previous point to this new point.
                let mut new_dwr = dwr_prior;
                if new_dwr == R_ZERO {
                    new_dwr = R_EPS; // Prevent pathological zero-length steps
                }
                prev.dwr = new_dwr;
                gl.items[prev_idx] = prev;
            } else {
                debug_assert!(
                    dwr_prior == R_ZERO,
                    "Illegal distance when inserting into end-of-route segment"
                );
            }
        }

        // Insert the new node.
        gl.items.insert(irpt as usize, *prpt);

        // If not inserting at the end, adjust the inserted node's dwr
        // so the total distance along the original segment is preserved.
        if (irpt as usize) < gl.items.len() - 1 {
            let mut inserted = gl.items[irpt as usize];
            if inserted.dwr != R_ZERO {
                if dwr_total == R_ZERO {
                    return Err("Overwriting end of route".to_string());
                }
                let mut new_dwr = dwr_total - dwr_prior;
                if new_dwr <= R_ZERO {
                    new_dwr = R_EPS; // Prevent pathological zero-length steps
                }
                inserted.dwr = new_dwr;
                gl.items[irpt as usize] = inserted;
                *prpt = inserted;
            }
        } else {
            // End-of-subroute node must have dwr == 0
            if prpt.dwr != R_ZERO {
                return Err("Invalid end sub-node dwr".to_string());
            }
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
            //bmat34_fwd: Bmat34::identity(),
            bmat34_fwd: nalgebra::Matrix3x4::<f32>::identity(),
            aevpull: AevPull::default(),
            r_scale_step: 1.0,
            //bmat34_cur: Bmat34::identity(),
            bmat34_cur: nalgebra::Matrix3x4::<f32>::identity(),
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
    //pub fn init_xfrm_rot(&mut self, bmat: Bmat34) {
    pub fn init_xfrm_rot(&mut self, bmat: nalgebra::Matrix3x4::<f32>) {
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
    fn actor_set_pscen_creates_body() {
        let mut a = Actor::new();
        a.ptmpl = Some(Rc::new(RefCell::new(Tmpl::default())));

        let scen = Rc::new(RefCell::new(Scen::default()));
        let result = a.set_pscen(scen.clone());
        assert!(result.is_ok());
        assert!(a.has_scene());
        assert!(a.has_body());

        // Re-setting with the same scene should be a no-op
        assert!(a.set_pscen(scen).is_ok());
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
        
        //let bmat = Bmat34::identity();
        let bmat = nalgebra::Matrix3x4::<f32>::identity();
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
        //let bmat = Bmat34::identity();
        let bmat = nalgebra::Matrix3x4::<f32>::identity();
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
    fn actor_insert_route_point_adjusts_distances() {
        let mut a = Actor::new();
        a.create_groups().expect("Create groups");

        // Start with two points separated by distance 2.0
        a.add_route_point(Rpt { xyz: Xyz::zero(), dwr: 0.0 }).unwrap();
        a.add_route_point(Rpt { xyz: Xyz::new(2.0, 0.0, 0.0), dwr: 0.0 }).unwrap();
        assert_eq!(a.pglrpt.as_ref().unwrap().borrow().items[0].dwr, 2.0);

        // Insert a middle point at (1,0,0) splitting the original segment in half.
        let mut mid = Rpt { xyz: Xyz::new(1.0, 0.0, 0.0), dwr: 1.0 };
        a._f_insert_gg_rpt(1, &mut mid, 1.0).unwrap();

        let gl = a.pglrpt.as_ref().unwrap().borrow();
        assert_eq!(gl.items.len(), 3);
        assert_eq!(gl.items[0].dwr, 1.0);
        assert_eq!(gl.items[1].dwr, 1.0);
        assert_eq!(gl.items[2].dwr, 0.0);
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
            aet: Aet::Actn,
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
        
        let aev1 = Aev { aet: Aet::Actn, nfrm: 10, rtel: Rtel::default() };
        let aev2 = Aev { aet: Aet::Cost, nfrm: 30, rtel: Rtel::default() };
        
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
        let aev = Aev { aet: Aet::Actn, nfrm: 10, rtel: Rtel::default() };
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
        
        let aev = Aev { aet: Aet::Actn, nfrm: 10, rtel: Rtel::default() };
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
        
        let aev = Aev { aet: Aet::Actn, nfrm: 20, rtel: Rtel::default() };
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
        a.add_event(Aev { aet: Aet::Actn, nfrm: 5, rtel: Rtel::default() }).unwrap();
        a.add_event(Aev { aet: Aet::Actn, nfrm: 15, rtel: Rtel::default() }).unwrap();
        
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
        let smm = Smm { aev: Aev { aet: Aet::Actn, nfrm: 5, rtel: Rtel::default() }, aevsnd: Aevsnd::default() };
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
        a.add_sound_motion(Smm { aev: Aev { aet: Aet::Actn, nfrm: 5, rtel: Rtel::default() }, aevsnd: Aevsnd::default() }).unwrap();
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
        a.add_event(Aev { aet: Aet::Actn, nfrm: 3, rtel: Rtel::default() }).unwrap();
        a.add_sound_motion(Smm { aev: Aev { aet: Aet::Cost, nfrm: 4, rtel: Rtel::default() }, aevsnd: Aevsnd::default() }).unwrap();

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
        a.add_event(Aev { aet: Aet::Cost, nfrm: 8, rtel: Rtel::default() }).unwrap();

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
        a.borrow_mut().add_event(Aev { aet: Aet::Actn, nfrm: 7, rtel: Rtel::default() }).unwrap();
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
