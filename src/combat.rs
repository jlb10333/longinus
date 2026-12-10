use std::{
  collections::{HashMap, HashSet},
  f32::consts::PI,
  hash::Hash,
  rc::Rc,
};

use crate::{
  GameInput, SystemDeps,
  ability::{AbilitySystem, ManaTanksActiveInfo},
  balance::BALANCING,
  controls::{ControlsSystem, angle_from_vec},
  ecs::{ComponentSet, ExplodeOnCollision, Id, PersistDestruction, SimpleSprite, StatusEffect},
  load_map::{MapSystem, PLAYER_PROJECTILE_INTERACTION_GROUPS},
  menu::MenuSystem,
  physics::PhysicsSystem,
  sprite,
  system::{GetDeps, System},
  system_deps,
  units::{PhysicsVector, ScreenVector, UnitConvert, UnitConvert2},
};
use itertools::Itertools;
use rapier2d::{
  na::{ArrayStorage, Const, Matrix, Vector2},
  prelude::*,
};

pub fn distance_projection_physics(angle: f32, distance: f32) -> PhysicsVector {
  PhysicsVector::from_vec(vector![angle.cos() * distance, -angle.sin() * distance])
}

pub fn distance_projection_screen(angle: f32, distance: f32) -> ScreenVector {
  ScreenVector::from_vec(vector![angle.cos() * distance, angle.sin() * distance])
}

const RETICLE_DISTANCE_SCREEN: f32 = 50.0;

pub fn get_reticle_pos(angle: f32) -> ScreenVector {
  distance_projection_screen(angle, RETICLE_DISTANCE_SCREEN)
}

pub struct Slot {
  pub offset: PhysicsVector,
  pub angle: f32,
}

#[derive(PartialEq, Eq, Hash, Clone, Copy, Debug)]
pub enum SlotPosition {
  FrontAhead,
  FrontDoubleLeft,
  FrontDoubleRight,
  Front45Left,
  Front45Right,
  SideLeft,
  SideRight,
  BackAhead,
  BackDoubleLeft,
  BackDoubleRight,
  Back45Left,
  Back45Right,
}

pub type ProjectileSlots = HashMap<SlotPosition, Slot>; // 12

const SLOT_DISTANCE_PHYSICS: f32 = 1.0;

pub fn get_slot_positions(reticle_angle: f32) -> ProjectileSlots {
  let slot = |position_angle_offset: f32, shoot_direction_angle_offset: f32| Slot {
    offset: distance_projection_physics(
      reticle_angle + position_angle_offset,
      SLOT_DISTANCE_PHYSICS,
    ),
    angle: reticle_angle + shoot_direction_angle_offset,
  };

  /* FRONT */

  let front_ahead = slot(0.0, 0.0);

  let front_double_left = slot(-PI / 8.0, 0.0);
  let front_double_right = slot(PI / 8.0, 0.0);

  let front_45_left = slot(-PI / 5.0, -PI / 5.0);
  let front_45_right = slot(PI / 5.0, PI / 5.0);

  /* SIDE */

  let side_left = slot(-PI / 2.0, -PI / 2.0);
  let side_right = slot(PI / 2.0, PI / 2.0);

  /* BACK */

  let back_ahead = slot(PI, PI);

  let back_double_left = slot(PI - PI / 8.0, PI);
  let back_double_right = slot(PI + PI / 8.0, PI);

  let back_45_left = slot(PI - PI / 5.0, PI - PI / 5.0);
  let back_45_right = slot(PI + PI / 5.0, PI + PI / 5.0);

  HashMap::from([
    (SlotPosition::FrontAhead, front_ahead),
    (SlotPosition::FrontDoubleLeft, front_double_left),
    (SlotPosition::FrontDoubleRight, front_double_right),
    (SlotPosition::Front45Left, front_45_left),
    (SlotPosition::Front45Right, front_45_right),
    (SlotPosition::SideLeft, side_left),
    (SlotPosition::SideRight, side_right),
    (SlotPosition::BackAhead, back_ahead),
    (SlotPosition::BackDoubleLeft, back_double_left),
    (SlotPosition::BackDoubleRight, back_double_right),
    (SlotPosition::Back45Left, back_45_left),
    (SlotPosition::Back45Right, back_45_right),
  ])
}

#[derive(Clone)]
pub struct Projectile {
  pub collider: Collider,
  pub initial_impulse: PhysicsVector,
  pub force_mod: f32,
}

impl Projectile {
  pub fn default(collider: Collider) -> Self {
    Self {
      collider,
      force_mod: 0.0,
      initial_impulse: PhysicsVector::zero(),
    }
  }
}

#[derive(Clone)]
pub struct Beam {
  pub angle: f32,
  pub thickness: f32,
}

#[derive(Clone)]
pub enum WeaponOutputKind {
  Projectile(Projectile),
  Beam(Beam),
}

#[derive(Clone)]
pub struct WeaponOutput {
  pub offset: PhysicsVector,
  pub damage: f32,
  pub component_set: ComponentSet,
  pub status_effects: List<(StatusEffect, f32)>,
  pub kind: WeaponOutputKind,
}

impl WeaponOutput {
  pub fn default(kind: WeaponOutputKind) -> Self {
    Self {
      offset: PhysicsVector::zero(),
      damage: 0.0,
      component_set: ComponentSet::new(),
      status_effects: list![],
      kind,
    }
  }
}

#[derive(Clone, Copy)]
enum WeaponOutputType {
  Plasma,
  Missile,
  Laser,
}

#[derive(Clone)]
pub struct Weapon {
  output_type: WeaponOutputType,
  slot_positions: HashTrieSet<SlotPosition>,
  damage_mod: f32,
  velocity_mod: f32,
  current_cooldown: f32,
  max_cooldown: f32,
  reversed: bool,
  mana_cost: f32,
  status_effects: List<(StatusEffect, f32)>,
  mana_free: bool,
  damage_free: bool,
}

impl Weapon {
  pub fn reduce_cooldown(&self) -> Self {
    let current_cooldown = if self.current_cooldown > 0.0 {
      self.current_cooldown - 1.0
    } else {
      self.current_cooldown
    };

    Self {
      current_cooldown,
      ..self.clone()
    }
  }

  pub fn fire_if_ready(
    &self,
    available_slots: ProjectileSlots,
    mana_tanks_info: ManaTanksActiveInfo,
  ) -> (Self, Vec<WeaponOutput>, f32) {
    if self.current_cooldown > 0.0 {
      return (self.clone(), Vec::new(), 0.0);
    }

    let slot_positions = if self
      .slot_positions
      .get(&SlotPosition::FrontDoubleLeft)
      .is_none()
      && self
        .slot_positions
        .get(&SlotPosition::FrontDoubleRight)
        .is_none()
    {
      &self.slot_positions.insert(SlotPosition::FrontAhead)
    } else {
      &self.slot_positions
    };

    let mana_cost =
      self.mana_cost * slot_positions.size() as f32 * if self.mana_free { 0.0 } else { 1.0 };

    if mana_tanks_info.total_mana_level() < mana_cost {
      return (self.clone(), Vec::new(), 0.0);
    }

    (
      Weapon {
        current_cooldown: self.max_cooldown,
        ..self.clone()
      },
      slot_positions
        .iter()
        .map(|slot_position| {
          let base_weapon_output = base_output_from_weapon_type(self.output_type);

          let slot = available_slots.get(slot_position).unwrap();

          match base_weapon_output.kind {
            WeaponOutputKind::Projectile(base_projectile) => {
              let initial_impulse = distance_projection_physics(
                slot.angle,
                base_speed_from_projectile_type(self.output_type) * self.velocity_mod,
              );
              WeaponOutput {
                kind: WeaponOutputKind::Projectile(Projectile {
                  collider: base_projectile.collider,
                  initial_impulse,
                  force_mod: base_projectile.force_mod,
                }),
                damage: base_weapon_output.damage
                  * self.damage_mod
                  * if self.damage_free { 0.0 } else { 1.0 },
                offset: slot.offset,
                component_set: base_weapon_output.component_set,
                status_effects: self.status_effects.clone(),
              }
            }
            WeaponOutputKind::Beam(_) => todo!(),
          }
        })
        .collect(),
      mana_cost,
    )
  }
}

fn base_output_from_weapon_type(weapon_output_type: WeaponOutputType) -> WeaponOutput {
  match weapon_output_type {
    WeaponOutputType::Plasma => WeaponOutput {
      damage: 10.0,
      component_set: ComponentSet::new().insert(SimpleSprite {
        kind: sprite::PlasmaProjectile,
      }),
      offset: PhysicsVector::zero(),
      status_effects: list![],
      kind: WeaponOutputKind::Projectile(Projectile {
        collider: ColliderBuilder::ball(0.15)
          .collision_groups(PLAYER_PROJECTILE_INTERACTION_GROUPS)
          .build(),
        force_mod: 0.0,
        initial_impulse: PhysicsVector::zero(),
      }),
    },
    WeaponOutputType::Missile => WeaponOutput {
      damage: BALANCING.player.missile_damage,
      component_set: ComponentSet::new()
        .insert(ExplodeOnCollision {
          radius: 1.5,
          strength: BALANCING.player.missile_explosion_strength,
          damage: 5.0,
          interaction_groups: PLAYER_PROJECTILE_INTERACTION_GROUPS,
        })
        .insert(SimpleSprite {
          kind: sprite::MissileProjectile,
        }),
      offset: PhysicsVector::zero(),
      status_effects: list![],
      kind: WeaponOutputKind::Projectile(Projectile {
        collider: ColliderBuilder::cuboid(0.3, 0.3)
          .collision_groups(PLAYER_PROJECTILE_INTERACTION_GROUPS)
          .build(),
        force_mod: 2.0,
        initial_impulse: PhysicsVector::zero(),
      }),
    },
    WeaponOutputType::Laser => todo!(),
  }
}

fn base_speed_from_projectile_type(projectile_type: WeaponOutputType) -> f32 {
  match projectile_type {
    WeaponOutputType::Plasma => BALANCING.weapons.plasma.base_speed,
    WeaponOutputType::Missile => 0.01,
    WeaponOutputType::Laser => 1.0,
  }
}

fn weapon_with_defaults(projectile_type: WeaponOutputType, max_cooldown: f32) -> Weapon {
  Weapon {
    output_type: projectile_type,
    max_cooldown,
    slot_positions: ht_set![],
    current_cooldown: max_cooldown,
    damage_mod: 1.0,
    velocity_mod: 1.0,
    reversed: false,
    mana_cost: 0.0,
    status_effects: list![],
    mana_free: false,
    damage_free: false,
  }
}

/* WeaponComponent Implementations */

// PLSM
fn plasma() -> Weapon {
  weapon_with_defaults(WeaponOutputType::Plasma, 30.0)
}

// MSLE
fn missile() -> Weapon {
  weapon_with_defaults(WeaponOutputType::Missile, 75.0)
}

// F2SL
fn front_2_slot(weapon: &Weapon) -> Weapon {
  Weapon {
    slot_positions: weapon
      .slot_positions
      .insert(SlotPosition::FrontDoubleLeft)
      .insert(SlotPosition::FrontDoubleRight),
    ..weapon.clone()
  }
}

// 45SL
fn forty_five_slot(weapon: &Weapon) -> Weapon {
  Weapon {
    slot_positions: weapon
      .slot_positions
      .insert(SlotPosition::Front45Left)
      .insert(SlotPosition::Front45Right),
    ..weapon.clone()
  }
}

// SDSL
fn side_slot(weapon: &Weapon) -> Weapon {
  Weapon {
    slot_positions: weapon
      .slot_positions
      .insert(SlotPosition::SideLeft)
      .insert(SlotPosition::SideRight),
    ..weapon.clone()
  }
}

// MRSL
fn mirror_slot(weapon: &Weapon) -> Weapon {
  Weapon {
    reversed: true,
    ..weapon.clone()
  }
}

// D75F
fn double_damage_75_freq(weapon: &Weapon) -> Weapon {
  Weapon {
    damage_mod: weapon.damage_mod * 1.3,
    max_cooldown: weapon.max_cooldown * 1.1,
    ..weapon.clone()
  }
}

// F75D
fn double_freq_75_damage(weapon: &Weapon) -> Weapon {
  Weapon {
    max_cooldown: weapon.max_cooldown * 0.7,
    damage_mod: weapon.damage_mod * 0.9,
    ..weapon.clone()
  }
}

// M4NC
fn mana_cost(weapon: &Weapon) -> Weapon {
  Weapon {
    damage_mod: weapon.damage_mod * 1.3,
    mana_cost: weapon.mana_cost + 0.2,
    ..weapon.clone()
  }
}

// DETR
fn deteriorate(weapon: &Weapon) -> Weapon {
  Weapon {
    status_effects: weapon
      .status_effects
      .push_front((StatusEffect::Deteriorate, 6.0)),
    mana_cost: weapon.mana_cost + 0.3,
    ..weapon.clone()
  }
}

// VLNR
fn vulnerable(weapon: &Weapon) -> Weapon {
  Weapon {
    status_effects: weapon
      .status_effects
      .push_front((StatusEffect::Vulnerable, 8.0)),
    mana_cost: weapon.mana_cost + 0.1,
    ..weapon.clone()
  }
}

// W3KR
fn weakness(weapon: &Weapon) -> Weapon {
  Weapon {
    status_effects: weapon
      .status_effects
      .push_front((StatusEffect::Weakness, 8.0)),
    mana_cost: weapon.mana_cost + 0.1,
    ..weapon.clone()
  }
}

// M4NF
fn mana_free(weapon: &Weapon) -> Weapon {
  Weapon {
    mana_free: true,
    damage_free: true,
    ..weapon.clone()
  }
}

pub type UnequippedModules = Vec<WeaponModuleKind>;

pub const EQUIP_SLOTS_WIDTH: i32 = 4;
pub const EQUIP_SLOTS_HEIGHT: i32 = 4;

pub type EquippedModules = Matrix<
  Option<WeaponModuleKind>,
  Const<{ EQUIP_SLOTS_HEIGHT as usize }>,
  Const<{ EQUIP_SLOTS_WIDTH as usize }>,
  ArrayStorage<
    Option<WeaponModuleKind>,
    { EQUIP_SLOTS_HEIGHT as usize },
    { EQUIP_SLOTS_WIDTH as usize },
  >,
>;

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
pub enum WeaponModuleKind {
  Plasma,
  Missile,
  Front2Slot,
  FortyFiveSlot,
  SideSlot,
  MirrorSlot,
  DoubleDamage75Freq,
  DoubleFreq75Damage,
  ManaCost,
  ManaFree,
  StatusDeteriorate,
  StatusVulnerable,
  StatusWeakness,
}

type Generator = fn() -> Weapon;
type Modulator = fn(&Weapon) -> Weapon;
type RcModulator = Rc<dyn Fn(&Weapon) -> Weapon>;

#[derive(Clone, Hash, PartialEq, Eq)]
pub enum Direction {
  Up,
  Down,
  Left,
  Right,
}
use Direction::*;
use rpds::{HashTrieSet, List, ht_set, list};
use serde::{Deserialize, Serialize};

#[derive(Clone)]
pub enum WeaponModule {
  Generator(Generator),
  Modulator(Rc<Modulator>, HashSet<Direction>),
}

pub fn weapon_module_from_kind(kind: WeaponModuleKind) -> WeaponModule {
  match kind {
    WeaponModuleKind::Plasma => WeaponModule::Generator(plasma),
    WeaponModuleKind::Missile => WeaponModule::Generator(missile),
    WeaponModuleKind::Front2Slot => {
      WeaponModule::Modulator(Rc::new(front_2_slot), HashSet::from([Down]))
    }
    WeaponModuleKind::FortyFiveSlot => {
      WeaponModule::Modulator(Rc::new(forty_five_slot), HashSet::from([Down]))
    }
    WeaponModuleKind::SideSlot => {
      WeaponModule::Modulator(Rc::new(side_slot), HashSet::from([Down]))
    }
    WeaponModuleKind::DoubleDamage75Freq => {
      WeaponModule::Modulator(Rc::new(double_damage_75_freq), HashSet::from([Left]))
    }
    WeaponModuleKind::DoubleFreq75Damage => {
      WeaponModule::Modulator(Rc::new(double_freq_75_damage), HashSet::from([Left]))
    }
    WeaponModuleKind::MirrorSlot => {
      WeaponModule::Modulator(Rc::new(mirror_slot), HashSet::from([Down]))
    }
    WeaponModuleKind::ManaCost => {
      WeaponModule::Modulator(Rc::new(mana_cost), HashSet::from([Left]))
    }
    WeaponModuleKind::StatusDeteriorate => {
      WeaponModule::Modulator(Rc::new(deteriorate), HashSet::from([Right]))
    }
    WeaponModuleKind::StatusVulnerable => {
      WeaponModule::Modulator(Rc::new(vulnerable), HashSet::from([Right]))
    }
    WeaponModuleKind::StatusWeakness => {
      WeaponModule::Modulator(Rc::new(weakness), HashSet::from([Right]))
    }
    WeaponModuleKind::ManaFree => {
      WeaponModule::Modulator(Rc::new(mana_free), HashSet::from([Left]))
    }
  }
}

fn append_to_all<K: Eq + Hash, V: Clone>(map: HashMap<K, Vec<V>>, new_v: V) -> HashMap<K, Vec<V>> {
  map
    .into_iter()
    .map(|(key, value)| (key, value.into_iter().chain([new_v.clone()]).collect_vec()))
    .collect::<HashMap<_, _>>()
}

fn build_adjacent_modules(
  equipped_modules: EquippedModules,
  current_module_position: Vector2<usize>,
  current_map: HashMap<SlotPosition, Vec<RcModulator>>,
) -> HashMap<SlotPosition, Vec<RcModulator>> {
  let module_left = if current_module_position.x == 0 {
    None
  } else {
    equipped_modules.data.0[current_module_position.y][current_module_position.x - 1]
      .map(weapon_module_from_kind)
      .and_then(|weapon_module| match weapon_module {
        WeaponModule::Generator(_) => None,
        WeaponModule::Modulator(modulator, attachment_points) => {
          if attachment_points.contains(&Right) {
            Some(build_adjacent_modules(
              equipped_modules,
              vector![current_module_position.x - 1, current_module_position.y],
              append_to_all(current_map, modulator),
            ))
          } else {
            None
          }
        }
      })
  };

  let module_right = if current_module_position.x >= (EQUIP_SLOTS_WIDTH - 1) as usize {
    None
  } else {
    equipped_modules.data.0[current_module_position.y][current_module_position.x + 1]
      .map(weapon_module_from_kind)
      .and_then(|weapon_module| match weapon_module {
        WeaponModule::Generator(_) => None,
        WeaponModule::Modulator(modulator, attachment_points) => {
          if attachment_points.contains(&Left) {
            Some(build_adjacent_modules(
              equipped_modules,
              vector![current_module_position.x + 1, current_module_position.y],
              append_to_all(current_map, modulator),
            ))
          } else {
            None
          }
        }
      })
  };

  let module_up = if current_module_position.y == 0 {
    None
  } else {
    equipped_modules.data.0[current_module_position.y - 1][current_module_position.x]
      .map(weapon_module_from_kind)
      .and_then(|weapon_module| match weapon_module {
        WeaponModule::Generator(_) => None,
        WeaponModule::Modulator(modulator, attachment_points) => {
          if attachment_points.contains(&Down) {
            Some(build_adjacent_modules(
              equipped_modules,
              vector![current_module_position.x, current_module_position.y - 1],
              append_to_all(current_map, modulator),
            ))
          } else {
            None
          }
        }
      })
  };

  let module_down = if current_module_position.y >= (EQUIP_SLOTS_HEIGHT - 1) as usize {
    None
  } else {
    equipped_modules.data.0[current_module_position.y + 1][current_module_position.x]
      .map(weapon_module_from_kind)
      .and_then(|weapon_module| match weapon_module {
        WeaponModule::Generator(_) => None,
        WeaponModule::Modulator(modulator, attachment_points) => {
          if attachment_points.contains(&Up) {
            Some(build_adjacent_modules(
              equipped_modules,
              vector![current_module_position.x, current_module_position.y + 1],
              append_to_all(current_map, modulator),
            ))
          } else {
            None
          }
        }
      })
  };

  [module_left, module_right, module_up, module_down]
    .iter()
    .flatten()
    .cloned()
    .fold(
      Rc::new(|weapon: &Weapon| weapon.clone()) as RcModulator,
      move |acc: Rc<dyn Fn(&Weapon) -> Weapon>, modulator: Rc<dyn Fn(&Weapon) -> Weapon>| {
        Rc::new(move |weapon: &Weapon| acc(&modulator(weapon))) as Rc<dyn Fn(&Weapon) -> Weapon>
      },
    )
}

fn build_weapons(equipped_modules: EquippedModules) -> Vec<Weapon> {
  equipped_modules
    .data
    .0
    .iter()
    .enumerate()
    .flat_map(|(y, row)| {
      row
        .clone()
        .iter()
        .enumerate()
        .filter_map(|(x, value)| {
          value.and_then(
            |weapon_module_kind| match weapon_module_from_kind(weapon_module_kind) {
              WeaponModule::Modulator(_, _) => None,
              WeaponModule::Generator(generator) => Some(build_adjacent_modules(
                equipped_modules,
                vector![x, y],
              )(&generator())),
            },
          )
        })
        .collect::<Vec<_>>()
    })
    /* Apply reverse on slots */
    .map(|weapon| Weapon {
      slot_positions: if weapon.reversed {
        weapon
          .slot_positions
          .iter()
          .flat_map(|&slot_position| {
            let reversed_slot_position = match slot_position {
              SlotPosition::Back45Left => Some(SlotPosition::Front45Left),
              SlotPosition::Back45Right => Some(SlotPosition::Front45Right),
              SlotPosition::BackAhead => Some(SlotPosition::FrontAhead),
              SlotPosition::BackDoubleLeft => Some(SlotPosition::FrontDoubleLeft),
              SlotPosition::BackDoubleRight => Some(SlotPosition::FrontDoubleRight),
              SlotPosition::Front45Left => Some(SlotPosition::Back45Left),
              SlotPosition::Front45Right => Some(SlotPosition::Back45Right),
              SlotPosition::FrontAhead => Some(SlotPosition::BackAhead),
              SlotPosition::FrontDoubleLeft => Some(SlotPosition::BackDoubleLeft),
              SlotPosition::FrontDoubleRight => Some(SlotPosition::BackDoubleRight),
              SlotPosition::SideLeft => None,
              SlotPosition::SideRight => None,
            };

            reversed_slot_position
              .map(|reversed_slot_position| vec![slot_position, reversed_slot_position])
              .unwrap_or(vec![slot_position])
          })
          .collect()
      } else {
        weapon.slot_positions.clone()
      },
      ..weapon.clone()
    })
    .collect::<Vec<_>>()
}

/*

WeaponModuleKind: enum
WeaponModule: enum(fn)

UnequippedModules: Vec<WeaponModuleKind>
EquippedModules: Matrix<WeaponModuleKind>

build: WeaponModuleKind -> WeaponModule -> Weapon



*/

/* CombatSystem */

// UnequippedModules
// EquippedModules
// Weapon
// Projectile

#[derive(Clone)]
pub struct CombatSystem {
  pub unequipped_modules: UnequippedModules,
  pub equipped_modules: EquippedModules,
  pub current_weapons: Vec<Weapon>,
  pub weapon_outputs: Vec<WeaponOutput>,
  pub exhausted_entities: HashTrieSet<(String, i32)>,
  pub reticle_angle: f32,
  pub total_mana_cost: f32,
  pub consumed_new_weapon_modules: List<(i32, WeaponModuleKind)>,
}

impl System for CombatSystem {
  type Input = GameInput;
  type LDeps = SystemDeps!(
    MenuSystem<Self::Input>,
    PhysicsSystem,
    MapSystem,
    ControlsSystem<Self::Input>,
    AbilitySystem
  );

  fn start<
    ProcessSystems: Clone + frunk::prelude::HList + frunk::hlist::Sculptor<Self::Deps, Indices> + 'static,
    Indices,
  >(
    ctx: Rc<crate::system::ProcessContext<Self::Input, ProcessSystems>>,
  ) -> Rc<Self>
  where
    Self: Sized,
  {
    let save_data = ctx.input.clone().save_data;

    /* Initialize default equipped weapons */
    let equipped_modules = EquippedModules::from_data(ArrayStorage(save_data.equipped_modules));

    Rc::new(Self {
      unequipped_modules: save_data.unequipped_modules,
      equipped_modules,
      current_weapons: build_weapons(equipped_modules),
      weapon_outputs: vec![],
      reticle_angle: 0.0,
      exhausted_entities: save_data.exhausted_entities,
      total_mana_cost: 0.0,
      consumed_new_weapon_modules: list![],
    })
  }

  fn update<
    ProcessSystems: Clone
      + frunk::prelude::HList
      + frunk::hlist::Sculptor<Self::Deps, Indices>
      + frunk::hlist::Sculptor<Self::LDeps, LIndices>
      + 'static,
    Indices,
    LIndices,
  >(
    self: Rc<Self>,
    ctx: Rc<crate::system::ProcessContext<Self::Input, ProcessSystems>>,
  ) -> Rc<Self> {
    let system_deps!(menu_system, _a) = Self::LDeps::get_deps(&ctx);

    if let Some(inventory_update) = &menu_system.inventory_update {
      return Rc::new(Self {
        unequipped_modules: inventory_update.unequipped_modules.clone(),
        equipped_modules: inventory_update.equipped_modules,
        current_weapons: build_weapons(inventory_update.equipped_modules),
        weapon_outputs: Vec::new(),
        reticle_angle: self.reticle_angle,
        exhausted_entities: self.exhausted_entities.clone(),
        total_mana_cost: 0.0,
        consumed_new_weapon_modules: list![],
      });
    }

    self
  }

  fn fixed_update<
    ProcessSystems: Clone
      + frunk::prelude::HList
      + frunk::hlist::Sculptor<Self::Deps, Indices>
      + frunk::hlist::Sculptor<Self::LDeps, LIndices>
      + 'static,
    Indices,
    LIndices,
  >(
    self: Rc<Self>,
    ctx: Rc<crate::system::ProcessContext<Self::Input, ProcessSystems>>,
  ) -> Rc<Self> {
    let system_deps!(
      _a,
      physics_system,
      map_system,
      controls_system,
      ability_system
    ) = Self::LDeps::get_deps(&ctx);

    /* Add new unequipped modules from item pickups */

    let unequipped_modules = self
      .unequipped_modules
      .iter()
      .chain(
        physics_system
          .new_weapon_modules
          .iter()
          .map(|(_, module)| module),
      )
      .cloned()
      .collect();

    /* Mark newly exhausted entities as exhausted */
    let exhausted_entities = self
      .exhausted_entities
      .iter()
      .cloned()
      .chain(
        physics_system
          .new_weapon_modules
          .iter()
          .map(|(id, _)| (map_system.current_map_name.clone(), *id)),
      )
      .chain(
        physics_system
          .acquired_health_tanks
          .iter()
          .map(|id| (map_system.current_map_name.clone(), *id)),
      )
      .chain(
        physics_system
          .destroyed_entities
          .iter()
          .filter_map(|(_, entity)| {
            if entity.components.get::<PersistDestruction>().is_some()
              && let Some(id) = entity.components.get::<Id>()
            {
              Some((map_system.current_map_name.clone(), id.id))
            } else {
              None
            }
          }),
      )
      .collect();

    /* Decrement cooldown for active weapons */
    let reduced_cooldown_weapons: Vec<Weapon> = self
      .current_weapons
      .iter()
      .map(Weapon::reduce_cooldown)
      .collect();

    let reticle_angle = if controls_system.right_stick.into_vec() == vector![0.0, 0.0] {
      self.reticle_angle
    } else {
      angle_from_vec(controls_system.right_stick)
    };

    let weapons_firing = if controls_system.firing {
      reduced_cooldown_weapons
        .iter()
        .map(|weapon| {
          weapon.fire_if_ready(get_slot_positions(reticle_angle), ability_system.mana_tanks)
        })
        .collect::<Vec<_>>()
    } else {
      reduced_cooldown_weapons
        .iter()
        .map(|weapon| (weapon.clone(), Vec::new(), 0.0))
        .collect::<Vec<_>>()
    };

    let new_weapons = weapons_firing
      .iter()
      .map(|(weapon, _, _)| weapon.clone())
      .collect();

    let weapon_outputs = weapons_firing
      .iter()
      .flat_map(|(_, projectiles, _)| projectiles.clone())
      .collect();

    let total_mana_cost = weapons_firing
      .iter()
      .fold(0.0, |total_mana_cost, (_, _, mana_cost)| {
        total_mana_cost + mana_cost
      });

    Rc::new(Self {
      unequipped_modules,
      equipped_modules: self.equipped_modules,
      current_weapons: new_weapons,
      weapon_outputs,
      reticle_angle,
      exhausted_entities,
      total_mana_cost,
      consumed_new_weapon_modules: physics_system.new_weapon_modules.clone(),
    })
  }
}
