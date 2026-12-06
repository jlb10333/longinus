use std::{
  any::{Any, TypeId},
  rc::Rc,
};

use rapier2d::{
  na::Vector2,
  prelude::{
    ColliderHandle, ColliderSet, ImpulseJointHandle, InteractionGroups, NarrowPhase,
    RigidBodyHandle, RigidBodySet,
  },
};
use rpds::{HashTrieMap, HashTrieSet, List};
use serde::Deserialize;
use struct_record::record;

use crate::{
  balance::{BALANCING, DefenderPrimeBalancing, StatusEffectBalancing},
  combat::WeaponModuleKind,
  effects::EffectKind,
  enemy::{
    EnemyAranea, EnemyAraneaQueen, EnemyDefender, EnemyDefenderPrime, EnemyGoblin, EnemyImp,
    EnemyLaserGate, EnemySeeker, EnemySeekerGenerator, EnemySniper, EnemySniperGenerator,
    dangler::EnemyDangler,
  },
  load_map::MapAbilityType,
  sprite::SimpleSpriteTextureKind,
};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum EntityHandle {
  RigidBody(RigidBodyHandle),
  Collider(ColliderHandle),
}

impl EntityHandle {
  pub fn colliders<'a>(&'a self, rigid_body_set: &'a RigidBodySet) -> Vec<&'a ColliderHandle> {
    match self {
      EntityHandle::Collider(collider_handle) => vec![collider_handle],
      EntityHandle::RigidBody(rigid_body_handle) => rigid_body_set[*rigid_body_handle]
        .colliders()
        .iter()
        .collect(),
    }
  }

  pub fn translation<'a>(
    &'a self,
    rigid_body_set: &'a RigidBodySet,
    collider_set: &'a ColliderSet,
  ) -> &'a Vector2<f32> {
    match self {
      EntityHandle::Collider(collider_handle) => collider_set[*collider_handle].translation(),
      EntityHandle::RigidBody(rigid_body_handle) => {
        rigid_body_set[*rigid_body_handle].translation()
      }
    }
  }

  pub fn intersecting_with_colliders(
    &self,
    rigid_body_set: &RigidBodySet,
    narrow_phase: &NarrowPhase,
  ) -> List<ColliderHandle> {
    self
      .colliders(rigid_body_set)
      .iter()
      .flat_map(|&&collider_handle| {
        narrow_phase
          .contact_pairs_with(collider_handle)
          .flat_map(move |contact_pair| {
            if contact_pair.has_any_active_contact {
              [contact_pair.collider1, contact_pair.collider2]
                .into_iter()
                .filter(|&other_handle| other_handle != collider_handle)
                .collect::<Vec<_>>()
            } else {
              vec![]
            }
          })
          .chain(
            narrow_phase
              .intersection_pairs_with(collider_handle)
              .flat_map(move |(collider1, collider2, colliding)| {
                if !colliding {
                  return vec![];
                }
                [collider1, collider2]
                  .into_iter()
                  .filter(|&other_handle| other_handle != collider_handle)
                  .collect::<Vec<_>>()
              }),
          )
      })
      .collect::<List<_>>()
  }

  pub fn as_rb_handle(&self) -> Option<&RigidBodyHandle> {
    if let Self::RigidBody(rb_handle) = self {
      Some(rb_handle)
    } else {
      None
    }
  }
}

#[derive(Clone)]
pub struct Entity {
  pub handle: EntityHandle,
  pub components: ComponentSet,
  pub label: String,
}

#[derive(Clone)]
pub struct ComponentSet {
  components: HashTrieMap<TypeId, Rc<dyn Component>>,
}

impl ComponentSet {
  pub fn new() -> Self {
    ComponentSet {
      components: HashTrieMap::new(),
    }
  }

  pub fn insert<Item>(&self, item: Item) -> Self
  where
    Item: Component,
  {
    let type_id = item.type_id();

    if self.components.contains_key(&type_id) {
      return self.clone();
    }

    Self {
      components: self
        .components
        .insert(type_id, Rc::new(item) as Rc<dyn Component>),
    }
  }

  pub fn with<Item>(&self, item: Item) -> Self
  where
    Item: Component,
  {
    let type_id = item.type_id();

    let components = self
      .components
      .remove(&type_id)
      .insert(type_id, Rc::new(item) as Rc<dyn Component>);

    Self { components }
  }

  pub fn get<Item>(&self) -> Option<Rc<Item>>
  where
    Item: Component,
  {
    self
      .components
      .get(&TypeId::of::<Item>())
      .cloned()
      .map(|item| (item as Rc<dyn Any>).downcast::<Item>().unwrap())
  }
}

pub trait Component: Any {}

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
#[record(
  StatusEffectBalancing,
  StatusEffectsBalancing,
  "#[derive(Deserialize)] pub"
)]
pub enum StatusEffect {
  Bleed,
  Deteriorate,
  Explosion,
  Paralyze,
  Vulnerable,
  Weakness,
}

impl StatusEffect {
  // TODO: Move this onto the status effect applicaton (damager/building)
  pub fn initial_steps_left(&self) -> i32 {
    match self {
      Self::Bleed => BALANCING.status_effects.bleed.steps,
      Self::Deteriorate => BALANCING.status_effects.deteriorate.steps,
      Self::Explosion => BALANCING.status_effects.explosion.steps,
      Self::Paralyze => BALANCING.status_effects.paralyze.steps,
      Self::Vulnerable => BALANCING.status_effects.vulnerable.steps,
      Self::Weakness => BALANCING.status_effects.weakness.steps,
    }
  }
}

// Self::Bleed => 1,
// Self::Deteriorate => 600,
// Self::Explosion => 1,
// Self::Paralyze => 300,
// Self::Vulnerable => 1000,
// Self::Weakness => 1000,

#[derive(Clone, Default)]
pub struct Damageable {
  pub health: f32,
  pub max_health: f32,
  pub destroy_on_zero_health: bool,
  pub current_hitstun: f32,
  pub max_hitstun: f32,
  pub hurtboxes: Vec<ColliderHandle>,
  pub damaged: bool,
  pub status_effect_threshold: f32,
  pub building_status_effects: HashTrieMap<StatusEffect, f32>,
  pub applied_status_effects: List<(StatusEffect, i32)>,
  pub status_resistances: Vec<(StatusEffect, i32)>,
  pub visited_damagers: HashTrieSet<EntityHandle>,
}

impl Component for Damageable {}

impl Damageable {
  pub fn get_applied_status_effect_count(&self, given_status_effect: StatusEffect) -> usize {
    self
      .applied_status_effects
      .iter()
      .filter(|(status_effect, _)| *status_effect == given_status_effect)
      .count()
  }
}

#[derive(Clone, Default)]
pub struct Damager {
  pub damage: f32,
  pub hitboxes: Vec<ColliderHandle>,
  pub status_effects: List<(StatusEffect, f32)>,
}
impl Component for Damager {}

pub struct DestroyOnCollision;
impl Component for DestroyOnCollision {}

#[derive(Clone)]
pub enum Enemy {
  /* Dragonspawn */
  Goblin(EnemyGoblin),
  Imp(EnemyImp),
  Aranea(EnemyAranea),
  AraneaQueen(EnemyAraneaQueen),
  Dangler(EnemyDangler),
  /* Angelic Constructs */
  Defender(EnemyDefender),
  DefenderPrime(EnemyDefenderPrime),
  Seeker(EnemySeeker),
  SeekerGenerator(EnemySeekerGenerator),
  Sniper(EnemySniper),
  SniperGenerator(EnemySniperGenerator),
  LaserGate(EnemyLaserGate),
}
impl Component for Enemy {}

pub struct PersistDestruction;
impl Component for PersistDestruction {}

pub struct GivesItemOnCollision {
  pub weapon_module_kind: WeaponModuleKind,
}
impl Component for GivesItemOnCollision {}

pub struct IncreaseMaxHealthOnCollision {
  pub amount: f32,
}
impl Component for IncreaseMaxHealthOnCollision {}

pub struct AddManaTankOnCollision {
  pub rechargeable: bool,
}
impl Component for AddManaTankOnCollision {}

pub struct MapTransitionOnCollision {
  pub map_name: String,
  pub target_player_spawn_id: i32,
}
impl Component for MapTransitionOnCollision {}

pub struct SaveMenuOnCollision;
impl Component for SaveMenuOnCollision {}

pub struct DropOnDestroy {
  pub health_amount: f32,
  pub chance_health: f32,
  pub mana_amount: f32,
  pub chance_mana: f32,
}
impl Component for DropOnDestroy {}

pub struct HealOnCollision {
  pub amount: f32,
}
impl Component for HealOnCollision {}

pub struct GiveManaOnCollision {
  pub amount: f32,
}
impl Component for GiveManaOnCollision {}

pub struct TouchSensor {
  pub target_activation: f32,
}
impl Component for TouchSensor {}

pub struct GravitySource {
  pub strength: f32,
  pub activator_id: Option<i32>,
}
impl Component for GravitySource {}

pub struct Destroyed;
impl Component for Destroyed {}

pub struct GiveAbilityOnCollision {
  pub ability_type: MapAbilityType,
}
impl Component for GiveAbilityOnCollision {}

#[derive(Clone, Copy)]
pub struct ChainMountArea {
  pub target_mount_body: RigidBodyHandle,
}
impl Component for ChainMountArea {}

pub struct DanglerIndexedChainMount {
  pub index: i32,
  pub for_entity: Id,
  pub chain_mount_area: ChainMountArea,
}
impl Component for DanglerIndexedChainMount {}

pub struct Switch {
  pub joint: ImpulseJointHandle,
}
impl Component for Switch {}

pub struct Locomotor {
  pub joint: ImpulseJointHandle,
  pub reverse_direction: bool,
}
impl Component for Locomotor {}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ChainDirection {
  pub from: RigidBodyHandle,
  pub to: RigidBodyHandle,
}
pub struct ChainSegment {
  pub direction: ChainDirection,
}
impl Component for ChainSegment {}

pub struct SimpleActivatable {
  pub activation: f32,
  pub activator_id: i32,
}
impl Component for SimpleActivatable {}

pub struct Activator {
  pub activation: f32,
}
impl Component for Activator {}

pub struct ExplodeOnCollision {
  pub strength: f32,
  pub radius: f32,
  pub damage: f32,
  pub interaction_groups: InteractionGroups,
}
impl Component for ExplodeOnCollision {}

pub struct DestroyAfterFrames {
  pub last_frame_count: i64,
}
impl Component for DestroyAfterFrames {}

pub struct And {
  pub activator_ids: (i32, i32),
}
impl Component for And {}

pub struct Or {
  pub activator_ids: (i32, i32),
}
impl Component for Or {}

pub struct Gate {
  pub activator_id: i32,
  pub highest_historical_activation: f32,
}
impl Component for Gate {}

pub struct EnemyGate {
  pub enemy_id: Id,
}
impl Component for EnemyGate {}

pub struct Not {
  pub activator_id: i32,
}
impl Component for Not {}

pub struct Engine {
  pub activator_id: Option<i32>,
  pub currently_increasing: bool,
}
impl Component for Engine {}

pub struct Terminal {
  pub content: String,
  pub created_at: String,
}
impl Component for Terminal {}

pub struct SimpleSprite {
  pub kind: SimpleSpriteTextureKind,
}
impl Component for SimpleSprite {}

pub struct OnDestroyEffect {
  pub effect_kind: EffectKind,
  pub duration: i32,
}
impl Component for OnDestroyEffect {}

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
pub struct Id {
  pub id: i32,
}
impl Component for Id {}
