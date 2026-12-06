
use itertools::Itertools;
use macroquad::prelude::rand;
use rapier2d::{
  na::{Isometry2, OPoint, Vector2},
  prelude::*,
};
use rpds::{HashTrieMap, HashTrieSet, List, ht_map, list};
use std::{cell::RefCell, collections::HashMap, f32::consts::PI, rc::Rc};

use crate::{
  GameInput, SystemDeps, ability::AbilitySystem, balance::BALANCING, camera::CameraSystem, combat::{CombatSystem, WeaponModuleKind, WeaponOutputKind, distance_projection_physics}, controls::{ControlsSystem, angle_from_vec}, easing, ecs::{
    Activator, AddManaTankOnCollision, And, ChainMountArea, ChainDirection, ChainSegment, ComponentSet, Damageable, Damager, DanglerIndexedChainMount, DestroyAfterFrames, DestroyOnCollision, Destroyed, DropOnDestroy, Enemy, EnemyGate, Engine, Entity, EntityHandle, ExplodeOnCollision, Gate, GiveAbilityOnCollision, GiveManaOnCollision, GivesItemOnCollision, GravitySource, HealOnCollision, Id, IncreaseMaxHealthOnCollision, Locomotor, MapTransitionOnCollision, Not, OnDestroyEffect, Or, PersistDestruction, SaveMenuOnCollision, SimpleActivatable, SimpleSprite, StatusEffect, Switch, Terminal, TouchSensor,
  }, effects, enemy::{
    EnemyAranea, EnemyAraneaQueen, EnemyDefender, EnemyDefenderPrime, EnemyGoblin,
    EnemyGoblinState, EnemyImp, EnemyImpState, EnemyLaserGate, EnemySeeker, EnemySeekerGenerator,
    EnemySniper, EnemySniperGenerator, EnemySystem, dangler::EnemyDangler,
  }, graphics::{VIRTUAL_SCREEN_HEIGHT, VIRTUAL_SCREEN_WIDTH}, load_map::{
    BlockVariant, COLLISION_GROUP_CHAIN, COLLISION_GROUP_GRAVITY, COLLISION_GROUP_PLAYER,
    COLLISION_GROUP_PLAYER_INTERACTIBLE, COLLISION_GROUP_WALL, ENEMY_PROJECTILE_INTERACTION_GROUPS,
    EnemySpawnColliderHandles, EnemySpawnEnemy, Map, MapAbilityType, MapSystem, MapTile,
    PLAYER_INTERACTION_GROUPS,
  }, sprite, system::{GetDeps, System}, system_deps, units::{PhysicsVector, ScreenVector, UnitConvert2, vec_zero},
};

const PLAYER_SPEED_LIMIT: f32 = 5.5;

const CHAIN_SEGMENT_LENGTH: f32 = 0.5;
const CHAIN_SEGMENT_HEIGHT: f32 = 0.05;
pub const CHAIN_ANGULAR_DAMPING: f32 = 1.0;

pub const ENGINE_MAX_SPEED: f32 = 0.005;

const BUILDING_STATUS_EFFECT_DECLINE_RATE: f32 = 0.1;

#[derive(Clone)]
pub struct PhysicsSystem {
  pub rigid_body_set: RigidBodySet,
  pub collider_set: ColliderSet,
  pub integration_parameters: IntegrationParameters,
  pub physics_pipeline: Rc<RefCell<PhysicsPipeline>>,
  pub island_manager: IslandManager,
  pub broad_phase: DefaultBroadPhase,
  pub narrow_phase: NarrowPhase,
  pub impulse_joint_set: ImpulseJointSet,
  pub multibody_joint_set: MultibodyJointSet,
  pub ccd_solver: CCDSolver,
  pub player_handle: RigidBodyHandle,
  pub entities: HashTrieMap<EntityHandle, Rc<Entity>>,
  pub destroyed_entities: HashTrieMap<EntityHandle, Rc<Entity>>,
  pub particles: HashTrieMap<RigidBodyHandle, i64>,
  pub new_mana_tanks: List<(i32, Rc<AddManaTankOnCollision>)>,
  pub new_weapon_modules: List<(i32, WeaponModuleKind)>,
  pub new_abilities: List<MapAbilityType>,
  pub acquired_health_tanks: List<i32>,
  pub frame_count: i64,
  pub load_new_map: Option<(String, i32)>,
  pub save_point_contact: Option<i32>,
  pub save_point_contact_last_frame: Option<i32>,
  pub terminal_contact: Option<Rc<Terminal>>,
  pub terminal_contact_last_frame: Option<Rc<Terminal>>,
  pub mount_points_in_range: List<RigidBodyHandle>,
  pub incoming_mana: f32,
  pub hitstop_frames_left: i32,
}

const PLAYER_MAX_HITSTUN: f32 = 100.0;
fn load_new_map(
  map: &Map,
  map_name: &str,
  exhausted_entities: &HashTrieSet<(String, i32)>,
  target_player_spawn_id: i32,
  player_health: f32,
  player_max_health: f32,
  boost_acquired: bool,
  chain_acquired: bool,
) -> Rc<PhysicsSystem> {
  let mut rigid_body_set = RigidBodySet::new();
  let mut collider_set = ColliderSet::new();
  let mut multibody_joint_set = MultibodyJointSet::new();
  let mut impulse_joint_set = ImpulseJointSet::new();

  let player_spawn = map
    .player_spawns
    .iter()
    .find(|&player_spawn| player_spawn.id == target_player_spawn_id)
    .unwrap();

  /* MARK: Create the player. */
  let mut player_rigid_body = RigidBodyBuilder::dynamic()
    .translation(player_spawn.translation.into_vec())
    .build();
  player_rigid_body.wake_up(true);
  let player_collider = &ColliderBuilder::ball(BALANCING.player.size)
    .collision_groups(PLAYER_INTERACTION_GROUPS)
    .build();
  let player_handle = rigid_body_set.insert(player_rigid_body);
  let player_hurtbox_handle =
    collider_set.insert_with_parent(player_collider.clone(), player_handle, &mut rigid_body_set);

  let player = Entity {
    handle: EntityHandle::RigidBody(player_handle),
    components: ComponentSet::new()
      .insert(Damageable {
        health: player_health,
        max_health: player_max_health,
        max_hitstun: PLAYER_MAX_HITSTUN,
        hurtboxes: vec![player_hurtbox_handle],
        ..Default::default()
      })
      .insert(SimpleSprite {
        kind: sprite::Player,
      }),
    label: "player".to_string(),
  };

  let aranea_eggs = map
    .aranea_eggs
    .iter()
    .map(|(id, aranea_egg)| {
      let collider_handle = collider_set.insert(aranea_egg.collider.clone());

      let entity = Entity {
        handle: EntityHandle::Collider(collider_handle),
        components: ComponentSet::new().insert(SimpleSprite {
          kind: sprite::AraneaEgg,
        }),
        label: "aranea_egg".to_string(),
      };

      (id, (collider_handle, entity))
    })
    .collect::<HashMap<_, _>>();

  /* MARK: Spawn mount points. */
  let mount_points = map
    .mount_points
    .iter()
    .flat_map(|mount_point| {
      let mount_point_handle = rigid_body_set.insert(mount_point.rigid_body.clone());
      let zone_handle = collider_set.insert_with_parent(
        mount_point.zone.clone(),
        mount_point_handle,
        &mut rigid_body_set,
      );

      collider_set.insert_with_parent(
        mount_point.knob.clone(),
        mount_point_handle,
        &mut rigid_body_set,
      );

      let mount_point_entity = {
        Entity {
          handle: EntityHandle::RigidBody(mount_point_handle),
          components: ComponentSet::new().insert(Id { id: mount_point.id }),
          label: "mount".to_string(),
        }
      };

      let chain_mount_area = ChainMountArea {
        target_mount_body: mount_point_handle,
      };
      let components = ComponentSet::new().insert(chain_mount_area);
      let components = mount_point
        .indexed
        .as_ref()
        .map(|indexed_mount_point| {
          components.insert(DanglerIndexedChainMount {
            chain_mount_area,
            for_entity: Id {
              id: indexed_mount_point.id,
            },
            index: indexed_mount_point.index,
          })
        })
        .unwrap_or(components);

      [
        Entity {
          handle: EntityHandle::Collider(zone_handle),
          components,
          label: "zone".to_string(),
        },
        mount_point_entity,
      ]
    })
    .collect::<Vec<_>>();

  /* MARK: Spawn enemies. */
  let enemies = map
    .enemy_spawns
    .iter()
    .filter(|enemy_spawn| {
      !exhausted_entities.contains(&(
        map_name.to_string(),
        enemy_spawn.persist.as_ref().unwrap().id.id,
      ))
    })
    .flat_map(|enemy_spawn| {
      let id = enemy_spawn.persist.as_ref().expect("Expected enemy spawn persist information to be present when spawning enemies loaded from map").id;

      let handle = rigid_body_set.insert(enemy_spawn.rigid_body.clone());
      let hitboxes = enemy_spawn
        .hitboxes
        .iter()
        .map(|collider| {
          collider_set.insert_with_parent(collider.clone(), handle, &mut rigid_body_set)
        })
        .collect::<Vec<_>>();
      let hurtboxes = enemy_spawn
        .hurtboxes
        .iter()
        .map(|collider| {
          collider_set.insert_with_parent(collider.clone(), handle, &mut rigid_body_set)
        })
        .collect::<Vec<_>>();

      let enemy = match enemy_spawn.name {
        EnemySpawnEnemy::Goblin => Enemy::Goblin(EnemyGoblin {
          state: EnemyGoblinState::initial(),
        }),
        EnemySpawnEnemy::Imp => Enemy::Imp(EnemyImp {
          state: EnemyImpState::initial(),
        }),
        EnemySpawnEnemy::Aranea(egg_id) => {
          let egg_handle = aranea_eggs.get(&egg_id).unwrap().0;
          Enemy::Aranea(EnemyAranea::new(egg_handle))
        }
        EnemySpawnEnemy::AraneaQueen(egg_id) => {
          let aranea_egg = map.aranea_eggs.get(&egg_id).unwrap().collider.clone();
          let egg_handle = collider_set.insert(aranea_egg);
          Enemy::AraneaQueen(EnemyAraneaQueen::new(egg_handle))
        }
        EnemySpawnEnemy::Dangler(direction, max_mount_index) => {
          let initial_mount_point = mount_points.iter().find_map(|mount_point| {
            mount_point.components.get::<DanglerIndexedChainMount>().and_then(|indexed_mount_point| {
              if indexed_mount_point.index == 0 && indexed_mount_point.for_entity == id {
                Some(indexed_mount_point.chain_mount_area.target_mount_body)
              } else {None}
            })
          }).expect("Tried to spawn dangler but could not find initial mount point for it");
          
          Enemy::Dangler(EnemyDangler::new(direction.into(), max_mount_index, initial_mount_point))
        },
        EnemySpawnEnemy::Defender => Enemy::Defender(EnemyDefender::new()),
        EnemySpawnEnemy::DefenderPrime => Enemy::DefenderPrime(EnemyDefenderPrime::new()),
        EnemySpawnEnemy::Seeker => Enemy::Seeker(EnemySeeker),
        EnemySpawnEnemy::SeekerGenerator => {
          Enemy::SeekerGenerator(EnemySeekerGenerator { cooldown: 0 })
        }
        EnemySpawnEnemy::Sniper => Enemy::Sniper(EnemySniper::new()),
        EnemySpawnEnemy::SniperGenerator => Enemy::SniperGenerator(EnemySniperGenerator::new()),
        EnemySpawnEnemy::LaserGate => {
          Enemy::LaserGate(EnemyLaserGate::new(&enemy_spawn.rigid_body))
        }
      };

      let enemy_spawn_persist = enemy_spawn.persist.as_ref().unwrap();

      let base_components = enemy_spawn
        .into_entity_components(EnemySpawnColliderHandles {
          hitboxes,
          hurtboxes,
        })
        .insert(enemy.clone())
        .insert(enemy_spawn_persist.id);

      
      let components = if enemy_spawn_persist.persist_destruction {
        base_components.insert(PersistDestruction)
      } else {
        base_components
      };

      let additional_entities = match enemy {
        Enemy::Dangler(dangler) => chain_entities_raw(ChainDirection { from: handle, to: dangler.cur_mount_rigid_body }, None, None, None, &mut rigid_body_set, &mut collider_set, &mut impulse_joint_set).into_values().collect_vec(),
        _ => vec![]
      };
      
      [Entity {
        handle: EntityHandle::RigidBody(handle),
        components,
        label: "enemy".to_string(),
      }].into_iter().chain(additional_entities)
    })
    .collect::<Vec<_>>();

  /* MARK: Spawn item pickups. */
  let item_pickups = map
    .item_pickups
    .iter()
    .filter(|item_pickup| !exhausted_entities.contains(&(map_name.to_string(), item_pickup.id)))
    .map(|item_pickup| {
      let handle = collider_set.insert(item_pickup.collider.clone());
      Entity {
        handle: EntityHandle::Collider(handle),
        components: ComponentSet::new()
          .insert(GivesItemOnCollision {
            weapon_module_kind: item_pickup.weapon_module_kind,
          })
          .insert(Id { id: item_pickup.id })
          .insert(DestroyOnCollision)
          .insert(SimpleSprite {
            kind: sprite::WeaponModulePickup,
          }),
        label: "item".to_string(),
      }
    })
    .collect::<Vec<_>>();

  let health_tanks = map
    .health_tanks
    .iter()
    .filter(|health_tank| !exhausted_entities.contains(&(map_name.to_string(), health_tank.id)))
    .map(|health_tank| {
      let handle = collider_set.insert(health_tank.collider.clone());
      Entity {
        handle: EntityHandle::Collider(handle),
        components: ComponentSet::new()
          .insert(IncreaseMaxHealthOnCollision {
            amount: health_tank.capacity,
          })
          .insert(Id { id: health_tank.id })
          .insert(DestroyOnCollision)
          .insert(SimpleSprite {
            kind: sprite::HealthTankPickup,
          }),
        label: "health_tank".to_string(),
      }
    })
    .collect::<Vec<_>>();

  let mana_tanks = map
    .mana_tanks
    .iter()
    .filter(|mana_tank| !exhausted_entities.contains(&(map_name.to_string(), mana_tank.id)))
    .map(|mana_tank| {
      let handle = collider_set.insert(mana_tank.collider.clone());
      Entity {
        handle: EntityHandle::Collider(handle),
        components: ComponentSet::new()
          .insert(AddManaTankOnCollision {
            rechargeable: mana_tank.rechargeable,
          })
          .insert(Id { id: mana_tank.id })
          .insert(PersistDestruction)
          .insert(DestroyOnCollision)
          .insert(SimpleSprite {
            kind: sprite::ManaTankPickup,
          }),
        label: "mana_tank".to_string(),
      }
    })
    .collect::<Vec<_>>();

  /* MARK: Spawn map transitions. */
  let map_transitions = map
    .map_transitions
    .iter()
    .map(|map_transition| {
      collider_set.insert(map_transition.enemy_block_collider.clone());

      Entity {
        handle: EntityHandle::Collider(collider_set.insert(map_transition.collider.clone())),
        components: ComponentSet::new().insert(MapTransitionOnCollision {
          map_name: map_transition.map_name.clone(),
          target_player_spawn_id: map_transition.target_player_spawn_id,
        }),
        label: map_transition.map_name.clone(),
      }
    })
    .collect::<Vec<_>>();

  /* MARK: Spawn save points. */
  let save_points = map
    .save_points
    .iter()
    .map(|save_point| Entity {
      handle: EntityHandle::Collider(collider_set.insert(save_point.collider.clone())),
      components: ComponentSet::new()
        .insert(SaveMenuOnCollision)
        .insert(Id {
          id: save_point.player_spawn_id,
        })
        .insert(HealOnCollision { amount: 10000.0 })
        .insert(GiveManaOnCollision { amount: 10000.0 })
        .insert(SimpleSprite {
          kind: sprite::SavePoint,
        }),
      label: "save".to_string(),
    })
    .collect::<Vec<_>>();

  /* MARK: Spawn blocks */
  let blocks = map
    .blocks
    .iter()
    .map(|block| {
      let rigid_body_handle = rigid_body_set.insert(block.rigid_body.clone());
      collider_set.insert_with_parent(
        block.collider.clone(),
        rigid_body_handle,
        &mut rigid_body_set,
      );
      let dimensions =
        PhysicsVector::from_vec(block.collider.shape().as_cuboid().unwrap().half_extents * 2.0);
      Entity {
        handle: EntityHandle::RigidBody(rigid_body_handle),
        components: ComponentSet::new()
          .insert(Id { id: block.id })
          .insert(SimpleSprite {
            kind: match block.variant {
              BlockVariant::Angelic => sprite::AngelicBlock(dimensions),
              BlockVariant::Draconic => sprite::Block(dimensions),
            },
          }),
        label: format!("g{}", block.id),
      }
    })
    .collect::<Vec<_>>();

  /* MARK: Spawn touch sensors */
  let touch_sensors = map
    .touch_sensors
    .iter()
    .map(|touch_sensor| Entity {
      handle: EntityHandle::Collider(collider_set.insert(touch_sensor.collider.clone())),
      components: ComponentSet::new()
        .insert(TouchSensor {
          target_activation: touch_sensor.target_activation,
        })
        .insert(Activator { activation: 0.0 })
        .insert(Id {
          id: touch_sensor.id,
        }),
      label: "gt".to_string(),
    })
    .collect::<Vec<_>>();

  /* MARK: Spawn gravity sources */
  let gravity_sources = map
    .gravity_sources
    .iter()
    .map(|gravity_source| Entity {
      handle: EntityHandle::Collider(collider_set.insert(gravity_source.collider.clone())),
      components: ComponentSet::new().insert(GravitySource {
        strength: gravity_source.strength,
        activator_id: gravity_source.activator_id,
      }),
      label: "grav".to_string(),
    })
    .collect_vec();

  /* Spawn ability pickups */
  let ability_pickups = map
    .ability_pickups
    .iter()
    .filter_map(|ability_pickup| {
      let should_spawn_entity = match ability_pickup.ability_type {
        MapAbilityType::Boost => !boost_acquired,
        MapAbilityType::Chain => !chain_acquired,
      };

      if should_spawn_entity {
        Some(Entity {
          handle: EntityHandle::Collider(collider_set.insert(ability_pickup.collider.clone())),
          components: ComponentSet::new()
            .insert(GiveAbilityOnCollision {
              ability_type: ability_pickup.ability_type,
            })
            .insert(DestroyOnCollision),
          label: "ability".to_string(),
        })
      } else {
        None
      }
    })
    .collect::<Vec<_>>();

  /* MARK: Spawn chain switches */
  let chain_switches = map
    .chain_switches
    .iter()
    .flat_map(|chain_switch| {
      let target_mount_body = rigid_body_set.insert(chain_switch.mount_body.clone());
      collider_set.insert_with_parent(
        ColliderBuilder::ball(0.1)
          .collision_groups(InteractionGroups {
            memberships: Group::all(),
            filter: Group::empty(),
            ..Default::default()
          })
          .mass(1.0),
        target_mount_body,
        &mut rigid_body_set,
      );
      let joint_handle = impulse_joint_set.insert(
        target_mount_body,
        rigid_body_set.insert(chain_switch.switch_center.clone()),
        chain_switch.switch_joint,
        true,
      );

      [
        Entity {
          handle: EntityHandle::Collider(collider_set.insert(chain_switch.collider.clone())),
          components: ComponentSet::new().insert(ChainMountArea { target_mount_body }),
          label: "mount".to_string(),
        },
        Entity {
          handle: EntityHandle::RigidBody(target_mount_body),
          components: ComponentSet::new()
            .insert(Switch {
              joint: joint_handle,
            })
            .insert(Id {
              id: chain_switch.id,
            })
            .insert(Activator { activation: 0.0 }),
          label: "switch".to_string(),
        },
      ]
    })
    .collect::<Vec<_>>();

  /* MARK: Spawn locomotors */
  let locomotors = map
    .locomotors
    .iter()
    .map(|locomotor| {
      let base_handle = rigid_body_set.insert(locomotor.base.clone());
      let knob_handle = rigid_body_set.insert(locomotor.knob.clone());
      collider_set.insert_with_parent(
        ColliderBuilder::ball(0.1)
          .mass(1.0)
          .collision_groups(InteractionGroups {
            memberships: Group::all(),
            filter: Group::empty(),
            ..Default::default()
          }),
        knob_handle,
        &mut rigid_body_set,
      );
      let joint_handle = impulse_joint_set.insert(base_handle, knob_handle, locomotor.joint, true);
      Entity {
        handle: EntityHandle::RigidBody(knob_handle),
        components: ComponentSet::new()
          .insert(Locomotor {
            joint: joint_handle,
            reverse_direction: locomotor.reverse_direction,
          })
          .insert(Id { id: locomotor.id })
          .insert(SimpleActivatable {
            activation: 0.0,
            activator_id: locomotor.activator_id,
          }),
        label: "locomotor".to_string(),
      }
    })
    .collect::<Vec<_>>();

  /* MARK: Spawn ands. */
  let ands = map
    .ands
    .iter()
    .map(|and| {
      let and_handle = rigid_body_set.insert(and.rigid_body.clone());

      Entity {
        handle: EntityHandle::RigidBody(and_handle),
        components: ComponentSet::new()
          .insert(And {
            activator_ids: (and.activator_ids.0, and.activator_ids.1),
          })
          .insert(Activator { activation: 0.0 })
          .insert(Id { id: and.id }),
        label: "and".to_string(),
      }
    })
    .collect::<Vec<_>>();

  /* MARK: Spawn ors. */
  let ors = map
    .ors
    .iter()
    .map(|or| {
      let or_handle = rigid_body_set.insert(or.rigid_body.clone());

      Entity {
        handle: EntityHandle::RigidBody(or_handle),
        components: ComponentSet::new()
          .insert(Or {
            activator_ids: (or.activator_ids.0, or.activator_ids.1),
          })
          .insert(Activator { activation: 0.0 })
          .insert(Id { id: or.id }),
        label: "or".to_string(),
      }
    })
    .collect::<Vec<_>>();

  /* MARK: Spawn gates. */
  let gates = map
    .gates
    .iter()
    .map(|gate| {
      let gate_handle = rigid_body_set.insert(gate.rigid_body.clone());

      Entity {
        handle: EntityHandle::RigidBody(gate_handle),
        components: ComponentSet::new()
          .insert(Gate {
            activator_id: gate.activator_id,
            highest_historical_activation: 0.0,
          })
          .insert(Activator { activation: 0.0 })
          .insert(Id { id: gate.id }),
        label: "gate".to_string(),
      }
    })
    .collect::<Vec<_>>();

  /* MARK: Spawn enemy gates. */
  let enemy_gates = map
    .enemy_gates
    .iter()
    .map(|enemy_gate| {
      let handle = rigid_body_set.insert(enemy_gate.rigid_body.clone());

      Entity {
        handle: EntityHandle::RigidBody(handle),
        components: ComponentSet::new()
          .insert(EnemyGate {
            enemy_id: enemy_gate.enemy_id,
          })
          .insert(enemy_gate.id),
        label: "enemy_gate".to_string(),
      }
    })
    .collect::<Vec<_>>();

  /* MARK: Spawn nots. */
  let nots = map
    .nots
    .iter()
    .map(|not| {
      let not_handle = rigid_body_set.insert(not.rigid_body.clone());

      Entity {
        handle: EntityHandle::RigidBody(not_handle),
        components: ComponentSet::new()
          .insert(Not {
            activator_id: not.activator_id,
          })
          .insert(Activator { activation: 0.0 })
          .insert(Id { id: not.id }),
        label: "not".to_string(),
      }
    })
    .collect::<Vec<_>>();

  /* MARK: Spawn engines. */
  let engines = map
    .engines
    .iter()
    .map(|engine| {
      let engine_handle = rigid_body_set.insert(engine.rigid_body.clone());

      Entity {
        handle: EntityHandle::RigidBody(engine_handle),
        components: ComponentSet::new()
          .insert(Engine {
            activator_id: engine.activator_id,
            currently_increasing: true,
          })
          .insert(Activator { activation: 0.0 })
          .insert(Id { id: engine.id }),
        label: "engine".to_string(),
      }
    })
    .collect::<Vec<_>>();

  /* MARK: Spawn terminals. */
  let terminals = map
    .terminals
    .iter()
    .map(|terminal| {
      let collider_handle = collider_set.insert(terminal.collider.clone());

      Entity {
        handle: EntityHandle::Collider(collider_handle),
        components: ComponentSet::new().insert(Terminal {
          content: terminal.content.clone(),
          created_at: terminal.created_at.clone(),
        }),
        label: "terminal".to_string(),
      }
    })
    .collect::<Vec<_>>();

  /* MARK: Create the map colliders. */
  let map_tiles = map
    .colliders
    .iter()
    .map(|map_tile| match map_tile {
      MapTile::Wall(wall) => {
        if wall.damaging.is_none() && wall.damageable.is_none() {
          (
            Some((
              Isometry2::new(*wall.collider.translation(), 0.0),
              SharedShape::new(*wall.collider.shape().as_cuboid().unwrap()),
            )),
            None,
          )
        } else {
          let rigid_body_handle = rigid_body_set
            .insert(RigidBodyBuilder::fixed().translation(*wall.collider.translation()));
          let mut collider = wall.collider.clone();
          collider.set_translation(vec_zero());
          let collider = collider;
          let collider_handle = collider_set.insert_with_parent(
            collider.clone(),
            rigid_body_handle,
            &mut rigid_body_set,
          );

          let damager = wall.damaging.map(|damaging| Damager {
            damage: damaging,
            hitboxes: vec![collider_handle],
            ..Default::default()
          });
          let damageable = wall.damageable.map(|damageable| Damageable {
            health: damageable,
            max_health: damageable,
            destroy_on_zero_health: true,
            hurtboxes: vec![collider_handle],
            ..Default::default()
          });

          let label = format!(
            "{}{}",
            if damageable.is_some() { "D" } else { "" },
            if damager.is_some() { "H" } else { "" },
          );

          let component_set = ComponentSet::new();
          let component_set = if let Some(damager) = damager {
            component_set.insert(damager)
          } else {
            component_set
          };
          let component_set = if let Some(damageable) = damageable {
            component_set
              .insert(damageable)
              .insert(SimpleSprite {
                kind: sprite::BreakableTile,
              })
              .insert(OnDestroyEffect {
                duration: 5,
                effect_kind: effects::NoiseDissolve,
              })
          } else {
            component_set
          };

          let entity = Entity {
            handle: EntityHandle::RigidBody(rigid_body_handle),
            components: component_set,
            label,
          };
          (None, Some(entity))
        }
      }
    })
    .collect::<Vec<_>>();

  let static_walls = map_tiles
    .iter()
    .cloned()
    .filter_map(|(static_wall, _)| static_wall)
    .collect::<Vec<_>>();
  collider_set.insert(ColliderBuilder::compound(static_walls).collision_groups(
    InteractionGroups {
      memberships: COLLISION_GROUP_WALL,
      filter: Group::all(),
      ..Default::default()
    },
  ));

  let interactive_walls = map_tiles
    .iter()
    .cloned()
    .filter_map(|(_, interactive_wall)| interactive_wall)
    .collect::<Vec<_>>();

  /* MARK: Create other structures necessary for the simulation. */
  let integration_parameters = IntegrationParameters::default();
  let physics_pipeline = Rc::new(RefCell::new(PhysicsPipeline::new()));
  let mut island_manager = IslandManager::new();
  let mut broad_phase = DefaultBroadPhase::new();
  let mut narrow_phase = NarrowPhase::new();
  let mut ccd_solver: CCDSolver = CCDSolver::new();
  let entities = [player]
    .iter()
    .cloned()
    .chain(aranea_eggs.into_iter().map(|(_, (_, entity))| entity))
    .chain(enemies)
    .chain(interactive_walls)
    .chain(blocks)
    .chain(item_pickups)
    .chain(health_tanks)
    .chain(mana_tanks)
    .chain(ability_pickups)
    .chain(map_transitions)
    .chain(save_points)
    .chain(touch_sensors)
    .chain(gravity_sources)
    .chain(chain_switches)
    .chain(locomotors)
    .chain(mount_points)
    .chain(ands)
    .chain(ors)
    .chain(gates)
    .chain(enemy_gates)
    .chain(nots)
    .chain(engines)
    .chain(terminals)
    .map(|entity| (entity.handle, Rc::new(entity)))
    .collect::<HashTrieMap<_, _>>();

  /* MARK: Spawn glues. */
  map.glues.iter().for_each(|glue| {
    let entity_handle_1 = entities
      .iter()
      .find_map(|(handle, entity)| {
        entity.components.get::<Id>().and_then(|id| {
          if id.id == glue.attachments.0.0 {
            Some(handle)
          } else {
            None
          }
        })
      })
      .unwrap();

    let entity_handle_2 = if let Some(entity_id_2) = glue.attachments.1.0 {
      entities
        .iter()
        .find_map(|(handle, entity)| {
          entity.components.get::<Id>().and_then(|id| {
            if id.id == entity_id_2 {
              Some(handle)
            } else {
              None
            }
          })
        })
        .unwrap()
    } else {
      &EntityHandle::RigidBody(
        rigid_body_set.insert(
          RigidBodyBuilder::fixed()
            .translation(*entity_handle_1.translation(&rigid_body_set, &collider_set)),
        ),
      )
    };

    let rigid_body_handle_1 = match entity_handle_1 {
      EntityHandle::Collider(collider_handle) => collider_set[*collider_handle].parent().unwrap(),
      EntityHandle::RigidBody(rigid_body_handle) => *rigid_body_handle,
    };

    let rigid_body_handle_2 = match entity_handle_2 {
      EntityHandle::Collider(collider_handle) => collider_set[*collider_handle].parent().unwrap(),
      EntityHandle::RigidBody(rigid_body_handle) => *rigid_body_handle,
    };

    if glue.allow_rotation {
      impulse_joint_set.insert(
        rigid_body_handle_1,
        rigid_body_handle_2,
        RevoluteJointBuilder::new()
          .local_anchor1(glue.attachments.0.1.into())
          .local_anchor2(glue.attachments.1.1.into())
          .contacts_enabled(false),
        true,
      );
    } else {
      impulse_joint_set.insert(
        rigid_body_handle_1,
        rigid_body_handle_2,
        FixedJointBuilder::new()
          .local_anchor1(glue.attachments.0.1.into())
          .local_anchor2(glue.attachments.1.1.into()),
        true,
      );
    }
  });

  /* MARK: Step physics */
  physics_pipeline.borrow_mut().step(
    &vector![0.0, 0.0],
    &integration_parameters,
    &mut island_manager,
    &mut broad_phase,
    &mut narrow_phase,
    &mut rigid_body_set,
    &mut collider_set,
    &mut impulse_joint_set,
    &mut multibody_joint_set,
    &mut ccd_solver,
    &(),
    &(),
  );

  Rc::new(PhysicsSystem {
    rigid_body_set,
    collider_set,
    integration_parameters,
    physics_pipeline,
    island_manager,
    broad_phase,
    narrow_phase,
    impulse_joint_set,
    multibody_joint_set,
    ccd_solver,
    player_handle,
    entities,
    destroyed_entities: ht_map![],
    particles: ht_map![],
    frame_count: 0,
    new_mana_tanks: list![],
    new_weapon_modules: list![],
    new_abilities: list![],
    load_new_map: None,
    save_point_contact: None,
    save_point_contact_last_frame: None,
    terminal_contact: None,
    terminal_contact_last_frame: None,
    mount_points_in_range: list![],
    incoming_mana: 0.0,
    acquired_health_tanks: list![],
    hitstop_frames_left: 0,
  })
}

impl PhysicsSystem {
  pub fn query_collider(&self, collider_handle: ColliderHandle) -> Option<Rc<Entity>> {
    self
      .entities
      .iter()
      .find_map(|(handle, entity)| match *handle {
        EntityHandle::Collider(handle) => {
          if handle == collider_handle {
            Some(entity.to_owned())
          } else {
            None
          }
        }
        EntityHandle::RigidBody(handle) => {
          if let Some(rb_parent) = self.collider_set[collider_handle].parent()
            && handle == rb_parent
          {
            Some(entity.to_owned())
          } else {
            None
          }
        }
      })
  }
}

impl System for PhysicsSystem {
  type Input = GameInput;
  type Deps = SystemDeps!(MapSystem, CombatSystem);
  type LDeps = SystemDeps!(
    AbilitySystem,
    EnemySystem,
    CameraSystem,
    ControlsSystem<Self::Input>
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
    let system_deps!(map_system, combat_system) = Self::Deps::get_deps(&ctx);

    let map = &map_system.map;

    let save_data = &ctx.input.save_data;

    load_new_map(
      map,
      &map_system.current_map_name,
      &combat_system.exhausted_entities,
      map_system.target_player_spawn_id,
      save_data.player_health,
      save_data.player_max_health,
      save_data.acquired_boost,
      save_data.acquired_chain,
    )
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
    let system_deps!(map_system, combat_system) = Self::Deps::get_deps(&ctx);
    let system_deps!(ability_system, enemy_system, camera_system, controls_system) =
      Self::LDeps::get_deps(&ctx);

    let rng = rand::RandGenerator::new();
    rng.srand(self.frame_count as u64);

    let enemy_projectile_query_pipeline = self.broad_phase.as_query_pipeline(
      self.narrow_phase.query_dispatcher(),
      &self.rigid_body_set,
      &self.collider_set,
      QueryFilter::default().groups(ENEMY_PROJECTILE_INTERACTION_GROUPS),
    );

    if map_system.new_map {
      let player_entity = self
        .entities
        .get(&EntityHandle::RigidBody(self.player_handle))
        .unwrap();
      let player_damageable = player_entity.components.get::<Damageable>().unwrap();

      return load_new_map(
        &map_system.map,
        &map_system.current_map_name,
        &combat_system.exhausted_entities,
        map_system.target_player_spawn_id,
        player_damageable.health,
        player_damageable.max_health,
        ability_system.acquired_boost,
        ability_system.acquired_chain,
      );
    }

    let mut physics_pipeline = self.physics_pipeline.as_ref().borrow_mut();
    let mut island_manager = self.island_manager.clone();
    let mut broad_phase = self.broad_phase.clone();
    let mut narrow_phase = self.narrow_phase.clone();
    let mut impulse_joint_set = self.impulse_joint_set.clone();
    let mut multibody_joint_set = self.multibody_joint_set.clone();
    let mut ccd_solver = self.ccd_solver.clone();
    let rigid_body_set = &mut self.rigid_body_set.clone();
    let mut collider_set = self.collider_set.clone();

    let entities = self.entities.clone();

    let entities = entities
      .into_iter()
      .filter_map(|(&handle, entity)| {
        if entity.components.get::<Destroyed>().is_none()
          || handle == EntityHandle::RigidBody(self.player_handle)
        {
          return Some((handle, Rc::clone(entity)));
        }

        let removed_colliders = entity
          .handle
          .colliders(rigid_body_set)
          .into_iter()
          .copied()
          .collect::<Vec<ColliderHandle>>();

        match entity.handle {
          EntityHandle::RigidBody(rigid_body_handle) => {
            rigid_body_set.remove(
              rigid_body_handle,
              &mut island_manager,
              &mut collider_set,
              &mut impulse_joint_set,
              &mut multibody_joint_set,
              true,
            );
          }
          EntityHandle::Collider(collider_handle) => {
            collider_set.remove(collider_handle, &mut island_manager, rigid_body_set, true);
          }
        };
        narrow_phase.handle_user_changes(
          Some(&mut island_manager),
          &[],
          &removed_colliders,
          &mut collider_set,
          rigid_body_set,
          &(),
        );

        None
      })
      .collect::<HashTrieMap<_, _>>();

    /* MARK: Move the player */

    let next_player_impulse =
      player_movement_impulse(controls_system, &rigid_body_set[self.player_handle]);

    rigid_body_set[self.player_handle].apply_impulse(next_player_impulse, true);

    /* MARK: Perform boost */
    if let Some(boost_force) = ability_system.boost_force {
      rigid_body_set[self.player_handle].set_linvel(boost_force, true);
    }

    /* MARK: Remove gravity particles */
    let particles = self
      .particles
      .iter()
      .filter(|&(handle, last_frame)| {
        let entity_handle = EntityHandle::RigidBody(*handle);

        let colliding_gravity_sources = entity_handle
          .intersecting_with_colliders(rigid_body_set, &narrow_phase)
          .into_iter()
          .filter(|&&collider_handle| {
            entities
              .get(&EntityHandle::Collider(collider_handle))
              .and_then(|entity| entity.components.get::<GravitySource>())
              .is_some()
          })
          .copied()
          .collect_vec();

        let out_of_range = colliding_gravity_sources.is_empty();
        let hit_center =
          entity_handle
            .colliders(rigid_body_set)
            .into_iter()
            .any(|&collider_handle| {
              colliding_gravity_sources
                .iter()
                .any(|&gravity_source_handle| {
                  let particle_collider = &collider_set[collider_handle];
                  let gravity_source_collider = &collider_set[gravity_source_handle];

                  let distance = (particle_collider.translation()
                    - gravity_source_collider.translation())
                  .magnitude()
                  .abs();

                  distance < 0.1
                })
            });

        let last_frame_reached = self.frame_count >= *last_frame;

        let destroy = out_of_range || hit_center || last_frame_reached;

        if destroy {
          let removed_rigid_body = rigid_body_set
            .remove(
              *handle,
              &mut island_manager,
              &mut collider_set,
              &mut impulse_joint_set,
              &mut multibody_joint_set,
              true,
            )
            .unwrap();
          narrow_phase.handle_user_changes(
            Some(&mut island_manager),
            &[],
            removed_rigid_body.colliders(),
            &mut collider_set,
            rigid_body_set,
            &(),
          );
        }

        !destroy
      })
      .collect::<HashTrieMap<_, _>>();

    let buffer = 200.0;

    let top_left_corner =
      ScreenVector::from_vec(vector![-buffer, -buffer]).into_pos(camera_system.translation);
    let bottom_right_corner = ScreenVector::from_vec(vector![
      VIRTUAL_SCREEN_WIDTH + buffer,
      VIRTUAL_SCREEN_HEIGHT + buffer
    ])
    .into_pos(camera_system.translation);

    /* MARK: Spawn new gravity particles */
    let particles = particles
      .into_iter()
      .map(|(a, b)| (**a, **b))
      .chain(entities.iter().flat_map(|(handle, entity)| {
        if let Some(gravity_source) = entity.components.get::<GravitySource>()
          && let EntityHandle::Collider(collider_handle) = handle
        {
          let activation = if let Some(target_activator_id) = gravity_source.activator_id
            && let Some((_, entity)) = entities.iter().find(|(_, entity)| {
              if let Some(id) = entity.components.get::<Id>()
                && id.id == target_activator_id
              {
                true
              } else {
                false
              }
            })
            && let Some(activator) = entity.components.get::<Activator>()
          {
            activator.activation
          } else {
            1.0
          };
          if activation <= 0.1 {
            vec![]
          } else {
            let collider = collider_set[*collider_handle].clone();
            let ball = collider.shape().as_ball().unwrap();

            let area = PI * ball.radius.powf(2.0);

            let rate = area as i32 / 250;

            let remainder = self.frame_count % 10;
            let extra_particle = if ((rate * 10) % 10) < remainder as i32 {
              1
            } else {
              0
            };

            let rate = rate + extra_particle;

            (0..rate)
              .filter_map(|_| {
                let angle = rng.gen_range(0.0, 2.0 * PI);
                let distance = rng.gen_range(0.1, ball.radius);

                let translation =
                  collider.translation() + distance_projection_physics(angle, distance).into_vec();

                if translation.x < top_left_corner.x()
                  || translation.x > bottom_right_corner.x()
                  || translation.y > top_left_corner.y()
                  || translation.y < bottom_right_corner.y()
                {
                  return None;
                }

                let particle_collider =
                  ColliderBuilder::ball(0.01)
                    .mass(0.2)
                    .collision_groups(InteractionGroups::new(
                      COLLISION_GROUP_GRAVITY,
                      COLLISION_GROUP_GRAVITY,
                      InteractionTestMode::And,
                    ));
                let particle_rigid_body = RigidBodyBuilder::dynamic()
                  .translation(translation)
                  .enabled(true);

                let particle_handle = rigid_body_set.insert(particle_rigid_body);
                collider_set.insert_with_parent(particle_collider, particle_handle, rigid_body_set);

                let last_frame =
                  self.frame_count + BALANCING.graphics_config.gravity_particle_effect_lifetime;

                Some((particle_handle, last_frame))
              })
              .collect_vec()
          }
        } else {
          vec![]
        }
      }))
      .collect::<HashTrieMap<_, _>>();

    particles.iter().for_each(|(handle, _)| {
      rigid_body_set[*handle].set_linvel(vec_zero(), true);
    });

    /* MARK: Gravity source behavior */
    entities.iter().for_each(|(handle, entity)| {
      if let Some(gravity_source) = entity.components.get::<GravitySource>()
        && let EntityHandle::Collider(collider_handle) = handle
      {
        let collider_handle = *collider_handle;
        let strength = if let Some(target_activator_id) = gravity_source.activator_id
          && let Some((_, entity)) = entities.iter().find(|(_, entity)| {
            if let Some(id) = entity.components.get::<Id>()
              && id.id == target_activator_id
            {
              true
            } else {
              false
            }
          })
          && let Some(activator) = entity.components.get::<Activator>()
        {
          activator.activation
        } else {
          1.0
        } * gravity_source.strength;

        narrow_phase
          .intersection_pairs_with(collider_handle)
          .filter_map(|(collider1, collider2, colliding)| {
            if colliding {
              [collider1, collider2]
                .iter()
                .find(|other_handle| **other_handle != collider_handle)
                .cloned()
            } else {
              None
            }
          })
          .for_each(|other_handle| {
            let distance_vec = collider_set[collider_handle].translation()
              - collider_set[other_handle].translation();

            let distance_squared = distance_vec.magnitude_squared();
            let gravity_intensity = strength / distance_squared;

            let rigid_body_handle =
              if let Some(rigid_body_handle) = collider_set[other_handle].parent() {
                rigid_body_handle
              } else {
                return;
              };

            if particles.contains_key(&rigid_body_handle) {
              let linvel = *rigid_body_set[rigid_body_handle].linvel();

              rigid_body_set[rigid_body_handle].set_linvel(
                linvel
                  + distance_vec
                    * (gravity_intensity)
                    * BALANCING.graphics_config.gravity_particle_effect_speed,
                true,
              );
            } else {
              rigid_body_set[rigid_body_handle]
                .apply_impulse(distance_vec * gravity_intensity, true);
            }
          });
      }
    });

    let player_rigid_body = rigid_body_set[self.player_handle].clone();

    /* MARK: Fire all weapons */
    let new_weapon_outputs = combat_system
      .weapon_outputs
      .iter()
      .map(|weapon_output| match &weapon_output.kind {
        WeaponOutputKind::Projectile(projectile) => {
          let handle = rigid_body_set.insert(
            RigidBodyBuilder::dynamic()
              .translation(
                *rigid_body_set[self.player_handle].translation() + weapon_output.offset.into_vec(),
              )
              .rotation(
                projectile.initial_impulse.y().signum()
                  * projectile
                    .initial_impulse
                    .into_vec()
                    .angle(&vector![1.0, 0.0]),
              ),
          );
          let collider_handle =
            collider_set.insert_with_parent(projectile.collider.clone(), handle, rigid_body_set);

          let player_velocity = player_rigid_body.linvel();
          rigid_body_set[handle].set_linvel(*player_velocity, true);

          rigid_body_set[handle].apply_impulse(projectile.initial_impulse.into_vec(), true);

          rigid_body_set[handle].add_force(
            projectile.initial_impulse.into_vec().normalize() * projectile.force_mod,
            true,
          );

          let handle = EntityHandle::RigidBody(handle);

          (
            handle,
            Rc::new(Entity {
              handle,
              components: weapon_output
                .component_set
                .insert(DestroyOnCollision)
                .insert(Damager {
                  damage: weapon_output.damage,
                  hitboxes: vec![collider_handle],
                  status_effects: weapon_output.status_effects.clone(),
                }),
              label: "p".to_string(),
            }),
          )
        }
        WeaponOutputKind::Beam(_) => todo!(),
      })
      .collect::<HashTrieMap<_, _>>();

    let entities = entities.into_iter().chain(new_weapon_outputs.iter()).collect_vec();

    /* MARK: Carry out enemy behavior */

    let (entities, kill_chains, destroy_entities): (Vec<_>, Vec<_>, Vec<_>) = entities.iter()
      .map(|(_, entity)| -> (Vec<(EntityHandle, Rc<Entity>)>, Vec<ChainDirection>, Vec<RigidBodyHandle>) {
        let relevant_decision = enemy_system
          .decisions
          .iter()
          .find(|&decision| EntityHandle::RigidBody(decision.handle) == entity.handle);
        if relevant_decision.is_none() {
          return (vec![(entity.handle, (*entity).clone())], vec![], vec![]);
        }
        let relevant_decision = relevant_decision.unwrap();

        let EntityHandle::RigidBody(rigid_body_handle) = entity.handle else {
          return (vec![(
            entity.handle,
            Rc::new(Entity {
              components: entity.components.with(relevant_decision.enemy.clone()),
              ..entity.as_ref().clone()
            }),
          )], vec![], vec![]);
        };

        if let Some(damager) = entity.components.get::<Damager>() {
          damager.hitboxes.iter().for_each(|&collider_handle| {
            collider_set[collider_handle].set_enabled(!relevant_decision.hitboxes_disabled);
          });
        }

        entity
          .handle
          .colliders(rigid_body_set)
          .into_iter()
          .for_each(|&collider_handle| {
            collider_set[collider_handle].set_sensor(relevant_decision.colliders_sensor);
          });

        if let Some(movement_vel) = relevant_decision.movement_vel {
          rigid_body_set[rigid_body_handle].set_linvel(movement_vel, true);
        }
        rigid_body_set[rigid_body_handle].apply_impulse(relevant_decision.movement_force, true);
        if let Some(angvel) = relevant_decision.angvel {
          rigid_body_set[rigid_body_handle].set_angvel(angvel, true);
        }

        let rigid_body = rigid_body_set[rigid_body_handle].clone();

        let new_projectiles = relevant_decision
          .weapon_outputs
          .iter()
          .map(|weapon_output| match &weapon_output.kind {
            WeaponOutputKind::Projectile(projectile) => {
              let handle = rigid_body_set.insert(RigidBodyBuilder::dynamic().translation(
                *rigid_body_set[rigid_body_handle].translation() + weapon_output.offset.into_vec(),
              ));
              let collider_handle = collider_set.insert_with_parent(
                projectile.collider.clone(),
                handle,
                rigid_body_set,
              );

              let enemy_velocity = rigid_body.linvel();
              rigid_body_set[handle].set_linvel(*enemy_velocity, true);

              rigid_body_set[handle].apply_impulse(projectile.initial_impulse.into_vec(), true);

              (
                EntityHandle::RigidBody(handle),
                Rc::new(Entity {
                  handle: EntityHandle::RigidBody(handle),
                  components: weapon_output
                    .component_set
                    .insert(DestroyOnCollision)
                    .insert(Damager {
                      damage: weapon_output.damage,
                      hitboxes: vec![collider_handle],
                      status_effects: weapon_output.status_effects.clone(),
                    }),
                  label: "ep".to_string(),
                }),
              )
            }
            WeaponOutputKind::Beam(beam) => {
              let max_distance = 100.0;

              let origin = rigid_body.translation() + weapon_output.offset.into_vec();
              let rotation_angle = -rigid_body.rotation().angle() + beam.angle;
              let rotation_vec = distance_projection_physics(rotation_angle, 1.0).into_vec();

              let raycast = enemy_projectile_query_pipeline.cast_ray(
                &Ray::new(origin.into(), rotation_vec),
                max_distance,
                true,
              );

              let distance = raycast
                .map(|(_, distance)| distance)
                .unwrap_or(max_distance)
                + 0.05;

              let translation =
                origin + distance_projection_physics(rotation_angle, distance / 2.0).into_vec();

              let rigid_body_handle = rigid_body_set.insert(
                RigidBodyBuilder::dynamic()
                  .translation(translation)
                  .rotation(-rotation_angle),
              );

              let dimensions = PhysicsVector::from_vec(vector![distance, beam.thickness]);

              let collider_handle = collider_set.insert_with_parent(
                ColliderBuilder::cuboid(dimensions.x() / 2.0, dimensions.y() / 2.0)
                  .sensor(true)
                  .collision_groups(ENEMY_PROJECTILE_INTERACTION_GROUPS),
                rigid_body_handle,
                rigid_body_set,
              );

              (
                EntityHandle::RigidBody(rigid_body_handle),
                Rc::new(Entity {
                  handle: EntityHandle::RigidBody(rigid_body_handle),
                  components: ComponentSet::new()
                    .insert(Damager {
                      damage: weapon_output.damage,
                      hitboxes: vec![collider_handle],
                      status_effects: weapon_output.status_effects.clone(),
                    })
                    .insert(DestroyAfterFrames {
                      last_frame_count: self.frame_count + 2,
                    })
                    .insert(SimpleSprite {
                      kind: sprite::Beam((self.frame_count as i32 / 7) % 4, dimensions),
                    }),
                  label: "beam".to_string(),
                }),
              )
            }
          })
          .collect::<HashMap<_, _>>();
              
        let new_attached_chains = relevant_decision.attach_chain_mount_points.iter().flat_map(|mount_point| {
          chain_entities(ChainDirection { from: rigid_body_handle, to: *mount_point }, None, None, None, rigid_body_set, &mut collider_set, &mut impulse_joint_set)
        }).collect::<HashMap<_, _>>();

        let new_detached_chains = relevant_decision.detach_chain_mount_points.iter().map(|mount_point| ChainDirection { from: rigid_body_handle, to: *mount_point }).collect_vec();

        let (adjust_new_segments, adjust_destroyed_segments): (Vec<_>, Vec<_>) = relevant_decision.adjust_chains.iter().map(|(mount_point, target_length, increment)| {
          let direction = ChainDirection {from: rigid_body_handle, to: *mount_point};

          let chain_segments = entities.iter().filter_map(|(handle, entity)| {
            if let EntityHandle::RigidBody(rigid_body_handle) = handle && let Some(chain_segment) = entity.components.get::<ChainSegment>() && chain_segment.direction == direction {Some(*rigid_body_handle)} else {None}
          }).collect_vec();

          adjust_chain(direction, chain_segments, *target_length, *increment, rigid_body_set, &mut collider_set, &mut impulse_joint_set)
        }).map(|outcome| {
          match outcome {
            AdjustChainOutput::NewSegments(new_segments) => (new_segments, vec![]),
            AdjustChainOutput::DestroyedSegments(destroyed_segments) => (HashMap::new(), destroyed_segments)
          } 
        }).unzip();
        let adjust_new_segments = adjust_new_segments.into_iter().flatten();
        let adjust_destroyed_segments = adjust_destroyed_segments.into_iter().flatten().collect_vec();
        
        ([(
          entity.handle,
          Rc::new(Entity {
            components: entity.components.with(relevant_decision.enemy.clone()),
            ..entity.as_ref().clone()
          }),
        )]
        .into_iter()
        .chain(new_projectiles)
         .chain(new_attached_chains)
        .chain(adjust_new_segments)
        .chain(
          relevant_decision
            .enemies_to_spawn
            .iter()
            .map(|enemy_to_spawn| {
              let handle = rigid_body_set.insert(enemy_to_spawn.enemy_spawn.rigid_body.clone());
              let hitboxes = enemy_to_spawn
                .enemy_spawn
                .hitboxes
                .iter()
                .map(|collider| {
                  collider_set.insert_with_parent(collider.clone(), handle, rigid_body_set)
                })
                .collect::<Vec<_>>();
              let hurtboxes = enemy_to_spawn
                .enemy_spawn
                .hurtboxes
                .iter()
                .map(|collider| {
                  collider_set.insert_with_parent(collider.clone(), handle, rigid_body_set)
                })
                .collect::<Vec<_>>();
              rigid_body_set[handle].apply_impulse(enemy_to_spawn.initial_force, true);

              let enemy = match enemy_to_spawn.enemy_spawn.name {
                EnemySpawnEnemy::Goblin => Enemy::Goblin(EnemyGoblin {
                  state: EnemyGoblinState::initial(),
                }),
                EnemySpawnEnemy::Imp => Enemy::Imp(EnemyImp {
                  state: EnemyImpState::initial(),
                }),
                EnemySpawnEnemy::Aranea(_) => {
                  panic!("Cannot spawn aranea child")
                }
                EnemySpawnEnemy::AraneaQueen(_) => {
                  panic!("Cannot spawn aranea child")
                }
                EnemySpawnEnemy::Dangler(_, _) => {
                  panic!("Cannot spawn dangler child")
                }
                EnemySpawnEnemy::Defender => Enemy::Defender(EnemyDefender::new()),
                EnemySpawnEnemy::DefenderPrime => Enemy::DefenderPrime(EnemyDefenderPrime::new()),
                EnemySpawnEnemy::Seeker => Enemy::Seeker(EnemySeeker),
                EnemySpawnEnemy::SeekerGenerator => {
                  Enemy::SeekerGenerator(EnemySeekerGenerator { cooldown: 0 })
                }
                EnemySpawnEnemy::Sniper => Enemy::Sniper(EnemySniper::new()),
                EnemySpawnEnemy::SniperGenerator => {
                  Enemy::SniperGenerator(EnemySniperGenerator::new())
                }
                EnemySpawnEnemy::LaserGate => {
                  Enemy::LaserGate(EnemyLaserGate::new(&enemy_to_spawn.enemy_spawn.rigid_body))
                }
              };

              (
                EntityHandle::RigidBody(handle),
                Rc::new(Entity {
                  handle: EntityHandle::RigidBody(handle),
                  components: enemy_to_spawn
                    .enemy_spawn
                    .into_entity_components(EnemySpawnColliderHandles {
                      hitboxes,
                      hurtboxes,
                    })
                    .insert(enemy),
                  label: "child enemy".to_string(),
                }),
              )
            }),
        )
        .collect_vec(), new_detached_chains, adjust_destroyed_segments)
      }).multiunzip();
    let entities = entities.iter().flatten().collect_vec();
    let kill_chains = kill_chains.iter().flatten().collect_vec();
    let destroy_entities = destroy_entities.iter().flatten().map(|handle| EntityHandle::RigidBody(*handle)).collect_vec();
    
    let entities =
      entities
        .into_iter()
        .map(|(handle, entity)| {        
          if let Some(chain_segment) = entity.components.get::<ChainSegment>() && kill_chains.iter().copied().contains(&chain_segment.direction) {
            return (
              *handle,
              Rc::new(Entity {
                handle: *handle,
                label: entity.label.clone(),
                components: entity.components.with(Destroyed),
              }),
            );
          }
          if destroy_entities.contains(handle) {
            return (
              *handle,
              Rc::new(Entity {
                handle: *handle,
                label: entity.label.clone(),
                components: entity.components.with(Destroyed),
              }),
            );
          }

          (*handle, Rc::clone(entity))
        })
        .collect::<HashTrieMap<_, _>>();

    /* MARK: Spawn explosions for entities marked as explode on collision */
    let entities = entities
      .iter()
      .flat_map(|(handle, entity)| {
        if let Some(explode_on_collision) = entity.components.get::<ExplodeOnCollision>()
          && handle
            .colliders(rigid_body_set)
            .iter()
            .any(|&&collider_handle| {
              let collider = &collider_set[collider_handle];

              if collider.is_sensor() {
                narrow_phase
                  .intersection_pairs_with(collider_handle)
                  .any(|(_, _, is_intersecting)| is_intersecting)
              } else {
                narrow_phase
                  .contact_pairs_with(collider_handle)
                  .any(|contact_pair| contact_pair.has_any_active_contact)
              }
            })
        {
          let explosion = spawn_explosion(
            *handle.translation(rigid_body_set, &collider_set),
            explode_on_collision.as_ref(),
            &mut collider_set,
            rigid_body_set,
            self.frame_count,
          );

          vec![
            (*handle, Rc::clone(entity)),
            (explosion.handle, explosion.into()),
          ]
        } else {
          vec![(*handle, Rc::clone(entity))]
        }
      })
      .collect::<HashTrieMap<_, _>>();

    /* MARK: Damage all entities colliding with damagers */
    let (hitstop_frames, entities) = entities.iter().fold(
      (0, HashTrieMap::new()),
      fold_damageable_damage_taken(rigid_body_set, &narrow_phase, &collider_set, &entities),
    );

    /* MARK: Apply status effects and tick down */
    let entities =
      entities.into_iter().map(|(handle, entity)| {
        if let Some(damageable) = entity.components.get::<Damageable>() {
          let new_status_effects = damageable.building_status_effects.iter().filter_map(
            |(status_effect, built_amount)| {
              if *built_amount > damageable.status_effect_threshold {
                Some((*status_effect, status_effect.initial_steps_left()))
              } else {
                None
              }
            },
          );

          let applied_status_effects = damageable
            .applied_status_effects
            .iter()
            .filter_map(|(status_effect, steps_left)| {
              if *steps_left > 0 {
                Some((*status_effect, steps_left - 1))
              } else {
                None
              }
            })
            .chain(new_status_effects)
            .collect::<List<_>>();

          let building_status_effects = damageable
            .building_status_effects
            .iter()
            .filter_map(|(status_effect, applied_amount)| {
              if applied_amount - BUILDING_STATUS_EFFECT_DECLINE_RATE >= 0.0
                && *applied_amount <= damageable.status_effect_threshold
              {
                Some((
                  *status_effect,
                  applied_amount - BUILDING_STATUS_EFFECT_DECLINE_RATE,
                ))
              } else {
                None
              }
            })
            .collect::<HashTrieMap<_, _>>();

          let damageable = Damageable {
            applied_status_effects,
            building_status_effects,
            ..damageable.as_ref().clone()
          };

          (
            *handle,
            Rc::new(Entity {
              components: entity.components.with(damageable),
              ..entity.as_ref().clone()
            }),
          )
        } else {
          (*handle, Rc::clone(entity))
        }
      });

    /* MARK: Destroy all marked to be destroyed on this frame */
    let entities = entities.map(|(handle, entity)| {
      if let Some(destroy_after_frames) = entity.components.get::<DestroyAfterFrames>()
        && destroy_after_frames.last_frame_count <= self.frame_count
      {
        (
          handle,
          Rc::new(Entity {
            components: entity.components.with(Destroyed),
            ..entity.as_ref().clone()
          }),
        )
      } else {
        (handle, entity)
      }
    });

    /* MARK: Destroy all entities with 0 health marked as such */
    let entities = entities.map(|(handle, entity)| {
      if let Some(damageable) = entity.components.get::<Damageable>()
        && damageable.health <= 0.0
      {
        (
          handle,
          Rc::new(Entity {
            components: entity.components.with(Destroyed),
            ..entity.as_ref().clone()
          }),
        )
      } else {
        (handle, entity)
      }
    });

    /* MARK: Destroy colliding entities marked as destroy on collision */
    let entities = entities
      .map(|(handle, entity)| {
        let entity_destroyed = !(entity.components.get::<DestroyOnCollision>().is_none()
          || entity
            .handle
            .colliders(rigid_body_set)
            .iter()
            .flat_map(|&&collider_handle| {
              let collider = &collider_set[collider_handle];

              if collider.is_sensor() {
                narrow_phase
                  .intersection_pairs_with(collider_handle)
                  .flat_map(|(collider1, collider2, is_intersecting)| {
                    if is_intersecting {
                      vec![collider1, collider2]
                    } else {
                      vec![]
                    }
                  })
                  .collect::<Vec<_>>()
              } else {
                narrow_phase
                  .contact_pairs_with(collider_handle)
                  .flat_map(|contact_pair| {
                    if contact_pair.has_any_active_contact {
                      vec![contact_pair.collider1, contact_pair.collider2]
                    } else {
                      vec![]
                    }
                  })
                  .collect::<Vec<_>>()
              }
            })
            .filter(|collider_handle| {
              EntityHandle::Collider(*collider_handle) != entity.handle
                && !collider_set[*collider_handle].is_sensor()
            })
            .count()
            == 0);

        if entity_destroyed {
          (
            handle,
            Rc::new(Entity {
              components: entity.components.with(Destroyed),
              ..entity.as_ref().clone()
            }),
          )
        } else {
          (handle, entity)
        }
      })
      .collect::<Vec<_>>();

    /* MARK: Drop health pickups from entities with 0 health marked as such */
    let entities = entities
      .into_iter()
      .flat_map(|(handle, entity)| {
        if entity.components.get::<Destroyed>().is_none()
          || entity.components.get::<DropOnDestroy>().is_none()
        {
          return vec![(handle, entity)];
        };
        let drop_on_destroy = entity.components.get::<DropOnDestroy>().unwrap();

        let random = rng.gen_range(0.0, 1.0);
        let should_drop_health = random < drop_on_destroy.chance_health;
        let should_drop_mana = (1.0 - random) < drop_on_destroy.chance_mana;

        if should_drop_health {
          let new_handle = collider_set.insert(
            ColliderBuilder::ball(0.31)
              .collision_groups(InteractionGroups {
                memberships: COLLISION_GROUP_PLAYER_INTERACTIBLE,
                filter: COLLISION_GROUP_PLAYER,
                ..Default::default()
              })
              .sensor(true)
              .translation(*entity.handle.translation(rigid_body_set, &collider_set))
              .build(),
          );
          vec![
            (handle, entity),
            (
              EntityHandle::Collider(new_handle),
              Entity {
                handle: EntityHandle::Collider(new_handle),
                components: ComponentSet::new()
                  .insert(DestroyOnCollision)
                  .insert(HealOnCollision {
                    amount: drop_on_destroy.health_amount,
                  })
                  .insert(SimpleSprite {
                    kind: sprite::HealthPickup,
                  }),
                label: "health".to_string(),
              }
              .into(),
            ),
          ]
        } else if should_drop_mana {
          let new_handle = collider_set.insert(
            ColliderBuilder::ball(0.31)
              .collision_groups(InteractionGroups {
                memberships: COLLISION_GROUP_PLAYER_INTERACTIBLE,
                filter: COLLISION_GROUP_PLAYER,
                ..Default::default()
              })
              .sensor(true)
              .translation(*entity.handle.translation(rigid_body_set, &collider_set))
              .build(),
          );
          vec![
            (handle, entity),
            (
              EntityHandle::Collider(new_handle),
              Entity {
                handle: EntityHandle::Collider(new_handle),
                components: ComponentSet::new()
                  .insert(DestroyOnCollision)
                  .insert(GiveManaOnCollision {
                    amount: drop_on_destroy.mana_amount,
                  })
                  .insert(SimpleSprite {
                    kind: sprite::ManaPickup,
                  }),

                label: "mana".to_string(),
              }
              .into(),
            ),
          ]
        } else {
          vec![(handle, entity)]
        }
      })
      .collect::<HashTrieMap<_, _>>();

    /* MARK: Increase max health on collision */
    let (entities, acquired_health_tanks) = entities.iter().fold(
      (ht_map![], list![]),
      |(folded_entities, acquired_health_tanks): (HashTrieMap<_, _>, List<i32>),
       (&handle, entity)| {
        if let Some(damageable) = entity.components.get::<Damageable>() {
          let (incoming_max_health_increase, acquired_ids) = handle
            .intersecting_with_colliders(rigid_body_set, &narrow_phase)
            .iter()
            .fold(
              (0.0, list![]),
              |(incoming_max_health, acquired_ids), collider_handle| {
                if let Some(entity) = entities.get(&EntityHandle::Collider(*collider_handle))
                  && let Some(increase_max_health_on_collision) =
                    entity.components.get::<IncreaseMaxHealthOnCollision>()
                  && let Some(id) = entity.components.get::<Id>()
                {
                  (
                    incoming_max_health + increase_max_health_on_collision.amount,
                    acquired_ids.push_front(id.id),
                  )
                } else {
                  (incoming_max_health, acquired_ids)
                }
              },
            );

          (
            folded_entities.insert(
              handle,
              Rc::new(Entity {
                handle,
                label: entity.label.clone(),
                components: entity.components.with(Damageable {
                  max_health: damageable.max_health + incoming_max_health_increase,
                  ..(*damageable).clone()
                }),
              }),
            ),
            acquired_health_tanks
              .iter()
              .chain(acquired_ids.iter())
              .copied()
              .collect::<List<_>>(),
          )
        } else {
          (
            folded_entities.insert(handle, Rc::clone(entity)),
            acquired_health_tanks,
          )
        }
      },
    );

    /* MARK: Give mana tank on collision */
    let new_mana_tanks = entities.iter().fold(list![], |acc, (handle, entity)| {
      if let Some(gives_mana_tank) = entity.components.get::<AddManaTankOnCollision>()
        && let Some(id) = entity.components.get::<Id>()
        && handle
          .colliders(rigid_body_set)
          .iter()
          .any(|&entity_collider_handle| {
            rigid_body_set[self.player_handle]
              .colliders()
              .iter()
              .any(|player_collider| {
                narrow_phase
                  .intersection_pair(*entity_collider_handle, *player_collider)
                  .unwrap_or(false)
              })
          })
      {
        acc.push_front((id.id, gives_mana_tank))
      } else {
        acc
      }
    });

    /* MARK: Give items on collision */
    let new_weapon_modules = entities.iter().fold(list![], |acc, (handle, entity)| {
      if let Some(gives_item) = entity.components.get::<GivesItemOnCollision>()
        && let Some(id) = entity.components.get::<Id>()
        && handle
          .colliders(rigid_body_set)
          .iter()
          .any(|&entity_collider_handle| {
            rigid_body_set[self.player_handle]
              .colliders()
              .iter()
              .any(|player_collider| {
                narrow_phase
                  .intersection_pair(*entity_collider_handle, *player_collider)
                  .unwrap_or(false)
              })
          })
      {
        acc.push_front((id.id, gives_item.weapon_module_kind))
      } else {
        acc
      }
    });

    /* MARK: Give abilities on collision */
    let new_abilities = entities.iter().fold(list![], |acc, (handle, entity)| {
      if let Some(gives_ability) = entity.components.get::<GiveAbilityOnCollision>()
        && handle
          .colliders(rigid_body_set)
          .iter()
          .any(|&entity_collider_handle| {
            rigid_body_set[self.player_handle]
              .colliders()
              .iter()
              .any(|player_collider| {
                narrow_phase
                  .intersection_pair(*entity_collider_handle, *player_collider)
                  .unwrap_or(false)
              })
          })
      {
        acc.push_front(gives_ability.ability_type)
      } else {
        acc
      }
    });

    /* MARK: Load new map */
    let load_new_map = entities.iter().find_map(|(handle, entity)| {
      if handle
        .colliders(rigid_body_set)
        .iter()
        .all(|&collider_handle| {
          narrow_phase
            .intersection_pairs_with(*collider_handle)
            .filter(|(_, _, colliding)| *colliding)
            .count()
            == 0
        })
      {
        return None;
      }

      entity
        .components
        .get::<MapTransitionOnCollision>()
        .map(|map_transition_on_collision| {
          (
            map_transition_on_collision.map_name.clone(),
            map_transition_on_collision.target_player_spawn_id,
          )
        })
    });

    /* MARK: Save point interaction */
    let save_point_contact = entities.iter().find_map(|(handle, entity)| {
      if handle
        .colliders(rigid_body_set)
        .iter()
        .any(|&collider_handle| {
          narrow_phase
            .intersection_pairs_with(*collider_handle)
            .filter(|(_, _, colliding)| *colliding)
            .count()
            > 0
        })
        && entity.components.get::<SaveMenuOnCollision>().is_some()
        && let Some(id) = entity.components.get::<Id>()
      {
        Some(id.id)
      } else {
        None
      }
    });

    /* MARK: Terminal interaction */
    let terminal_contact = entities.iter().find_map(|(handle, entity)| {
      if let Some(terminal) = entity.components.get::<Terminal>()
        && !handle
          .intersecting_with_colliders(rigid_body_set, &narrow_phase)
          .is_empty()
      {
        Some(terminal)
      } else {
        None
      }
    });

    /* MARK: Heal from sensor collision mark as such */
    let entities = entities
      .iter()
      .map(|(&handle, entity)| {
        let damageable = entity.components.get::<Damageable>();

        if damageable.is_none() {
          return (handle, Rc::clone(entity));
        }
        let damageable = damageable.unwrap();

        let healing_sensors = entity
          .handle
          .colliders(rigid_body_set)
          .into_iter()
          .flat_map(|&collider_handle| {
            narrow_phase
              .intersection_pairs_with(collider_handle)
              .flat_map(|(collider1, collider2, has_active_contact)| {
                if !has_active_contact {
                  Vec::new()
                } else {
                  [collider1, collider2]
                    .iter()
                    .cloned()
                    .filter(|&handle| collider_handle != handle)
                    .collect::<Vec<_>>()
                }
              })
              .collect::<Vec<_>>()
          })
          .flat_map(|collider_handle| {
            entities
              .iter()
              .find(|(handle, _)| {
                handle
                  .colliders(rigid_body_set)
                  .iter()
                  .any(|&handle| *handle == collider_handle)
              })
              .and_then(|(_, entity)| entity.components.get::<HealOnCollision>())
          });

        let incoming_healing = healing_sensors.fold(0.0, |sum, healing| sum + healing.amount);

        (
          handle,
          Entity {
            components: entity.components.with(Damageable {
              health: (damageable.health + incoming_healing).min(damageable.max_health),
              ..(*damageable).clone()
            }),
            ..entity.as_ref().clone()
          }
          .into(),
        )
      })
      .collect::<HashTrieMap<_, _>>();

    /* Give mana on collision from entities marked as such */
    let incoming_mana = entities.iter().fold(0.0, |acc, (handle, entity)| {
      entity
        .components
        .get::<GiveManaOnCollision>()
        .map(|give_mana_on_collision| {
          if !handle
            .intersecting_with_colliders(rigid_body_set, &narrow_phase)
            .is_empty()
          {
            acc + give_mana_on_collision.amount
          } else {
            acc
          }
        })
        .unwrap_or(acc)
    });

    /* MARK: Initiate chain on selected mount point */
    let chain_entities = ability_system.chain_to_mount_point.map(|mount_point| chain_entities(ChainDirection { from: self.player_handle, to: mount_point }, None, None, None, rigid_body_set, &mut collider_set, &mut impulse_joint_set));

    let entities = if let Some(chain_entities) = chain_entities {
      entities
        .into_iter()
        .chain(&chain_entities)
        .map(|(&handle, entity)| (handle, Rc::clone(entity)))
        .collect::<HashTrieMap<_, _>>()
    } else {
      entities
    };

    /* MARK: Kill chain */
    let entities = if ability_system.kill_chain {
      entities
        .into_iter()
        .map(|(&handle, entity)| {
          if let Some(chain_segment) = entity.components.get::<ChainSegment>() && chain_segment.direction.from == self.player_handle {
            return (
              handle,
              Rc::new(Entity {
                handle,
                label: entity.label.clone(),
                components: entity.components.with(Destroyed),
              }),
            );
          }

          (handle, Rc::clone(entity))
        })
        .collect::<HashTrieMap<_, _>>()
    } else {
      entities
    };

    /* MARK: Calculate activation for chain switches */
    let entities = entities
      .into_iter()
      .map(|(&handle, entity)| {
        if let Some(switch) = entity.components.get::<Switch>()
          && entity.components.get::<Activator>().is_some()
        {
          let joint = impulse_joint_set.get_mut(switch.joint, true).unwrap();
          let prismatic = joint.data.as_prismatic_mut().unwrap();

          let activation = ((rigid_body_set[joint.body1].translation()
            - rigid_body_set[joint.body2].translation())
          .dot(&prismatic.local_axis1())
            + 1.0)
            / 2.0;

          let limits = prismatic.limits().unwrap();

          prismatic.set_motor_position(
            if activation > 0.5 {
              limits.min
            } else {
              limits.max
            },
            3.2,
            2.0,
          );

          prismatic.set_motor_velocity(if activation > 0.5 { -1.0 } else { 1.0 }, 1.0);

          (
            handle,
            Rc::new(Entity {
              handle,
              label: entity.label.clone(),
              components: entity.components.with(Activator { activation }),
            }),
          )
        } else {
          (handle, Rc::clone(entity))
        }
      })
      .collect::<HashTrieMap<_, _>>();

    /* MARK: Calculate activation for touch sensors */
    let entities = entities
      .into_iter()
      .map(|(&handle, entity)| {
        if let Some(touch_sensor) = entity.components.get::<TouchSensor>()
          && entity.components.get::<Activator>().is_some()
        {
          let activation = if !handle
            .intersecting_with_colliders(rigid_body_set, &narrow_phase)
            .is_empty()
          {
            touch_sensor.target_activation
          } else {
            0.0
          };
          (
            handle,
            Rc::new(Entity {
              handle,
              label: entity.label.clone(),
              components: entity.components.with(Activator { activation }),
            }),
          )
        } else {
          (handle, Rc::clone(entity))
        }
      })
      .collect::<HashTrieMap<_, _>>();

    /* MARK: Calculate activation for engines */

    let entities = entities
      .into_iter()
      .map(|(&handle, entity)| {
        if let Some(engine) = entity.components.get::<Engine>()
          && let Some(activator) = entity.components.get::<Activator>()
          && let Some(incoming_activation) = engine
            .activator_id
            .map(|activator_id| {
              entities.iter().find_map(|(_, entity)| {
                if let Some(activator) = entity.components.get::<Activator>()
                  && let Some(id) = entity.components.get::<Id>()
                  && activator_id == id.id
                {
                  Some(activator.activation)
                } else {
                  None
                }
              })
            })
            .unwrap_or(Some(1.0))
        {
          let activation_change = ENGINE_MAX_SPEED * incoming_activation;

          let (activation, currently_increasing) = if engine.currently_increasing {
            if activator.activation >= 1.0 {
              (activator.activation - activation_change, false)
            } else {
              (activator.activation + activation_change, true)
            }
          } else if activator.activation <= 0.0 {
            (activator.activation + activation_change, true)
          } else {
            (activator.activation - activation_change, false)
          };

          (
            handle,
            Rc::new(Entity {
              handle,
              label: format!("engine {}", activation),
              components: entity
                .components
                .with(Engine {
                  activator_id: engine.activator_id,
                  currently_increasing,
                })
                .with(Activator { activation }),
            }),
          )
        } else {
          (handle, Rc::clone(entity))
        }
      })
      .collect::<HashTrieMap<_, _>>();

    /* MARK: Calculate SimpleActivatable activation */
    let entities = entities
      .iter()
      .map(|(&handle, entity)| {
        if let Some(activatable) = entity.components.get::<SimpleActivatable>()
          && let Some(activation) = entities.iter().find_map(|(_, entity)| {
            if let Some(activator) = entity.components.get::<Activator>()
              && let Some(id) = entity.components.get::<Id>()
              && activatable.activator_id == id.id
            {
              Some(activator.activation)
            } else {
              None
            }
          })
        {
          (
            handle,
            Rc::new(Entity {
              handle,
              components: entity.components.with(SimpleActivatable {
                activation,
                activator_id: activatable.activator_id,
              }),
              label: entity.label.clone(),
            }),
          )
        } else {
          (handle, Rc::clone(entity))
        }
      })
      .collect::<HashTrieMap<_, _>>();

    /* MARK: Calculate And activation */
    let entities = entities
      .iter()
      .map(|(&handle, entity)| {
        if let Some(and) = entity.components.get::<And>()
          && let Some((activation_1, activation_2)) = entities
            .iter()
            .filter_map(|(_, entity)| {
              if let Some(activator) = entity.components.get::<Activator>()
                && let Some(id) = entity.components.get::<Id>()
                && (and.activator_ids.0 == id.id || and.activator_ids.1 == id.id)
              {
                Some(activator.activation)
              } else {
                None
              }
            })
            .collect_tuple()
        {
          let activation = (activation_1 + activation_2 - 1.0).max(0.0);
          (
            handle,
            Rc::new(Entity {
              handle,
              label: format!("and {}", activation),
              components: entity.components.with(Activator { activation }),
            }),
          )
        } else {
          (handle, Rc::clone(entity))
        }
      })
      .collect::<HashTrieMap<_, _>>();

    /* MARK: Calculate Or activation */
    let entities = entities
      .iter()
      .map(|(&handle, entity)| {
        if let Some(or) = entity.components.get::<Or>()
          && let Some((activation_1, activation_2)) = entities
            .iter()
            .filter_map(|(_, entity)| {
              if let Some(activator) = entity.components.get::<Activator>()
                && let Some(id) = entity.components.get::<Id>()
                && (or.activator_ids.0 == id.id || or.activator_ids.1 == id.id)
              {
                Some(activator.activation)
              } else {
                None
              }
            })
            .collect_tuple()
        {
          let activation = (activation_1 + activation_2).min(1.0);
          (
            handle,
            Rc::new(Entity {
              handle,
              label: format!("or {}", activation),

              components: entity.components.with(Activator { activation }),
            }),
          )
        } else {
          (handle, Rc::clone(entity))
        }
      })
      .collect::<HashTrieMap<_, _>>();

    /* MARK: Calculate Gate activation */
    let entities = entities
      .iter()
      .map(|(&handle, entity)| {
        if let Some(gate) = entity.components.get::<Gate>()
          && let Some(incoming_activation) = entities.iter().find_map(|(_, entity)| {
            if let Some(activator) = entity.components.get::<Activator>()
              && let Some(id) = entity.components.get::<Id>()
              && gate.activator_id == id.id
            {
              Some(activator.activation)
            } else {
              None
            }
          })
        {
          let activation = incoming_activation.max(gate.highest_historical_activation);
          (
            handle,
            Rc::new(Entity {
              handle,
              label: format!("gate {}", activation),
              components: entity.components.with(Activator { activation }).with(Gate {
                activator_id: gate.activator_id,
                highest_historical_activation: activation,
              }),
            }),
          )
        } else {
          (handle, Rc::clone(entity))
        }
      })
      .collect::<HashTrieMap<_, _>>();

    /* MARK: Calculate Enemy Gate activation */
    let entities = entities
      .iter()
      .map(|(&handle, entity)| {
        if let Some(enemy_gate) = entity.components.get::<EnemyGate>() {
          let enemy_exists = entities.iter().any(|(_, entity)| {
            entity
              .components
              .get::<Id>()
              .map(|id| *id == enemy_gate.enemy_id)
              .unwrap_or(false)
          });

          let activation = if enemy_exists { 0.0 } else { 1.0 };
          (
            handle,
            Rc::new(Entity {
              handle,
              label: format!("gate {}", activation),
              components: entity.components.with(Activator { activation }),
            }),
          )
        } else {
          (handle, Rc::clone(entity))
        }
      })
      .collect::<HashTrieMap<_, _>>();

    /* MARK: Calculate Not activation */
    let entities = entities
      .iter()
      .map(|(&handle, entity)| {
        if let Some(not) = entity.components.get::<Not>()
          && let Some(incoming_activation) = entities.iter().find_map(|(_, entity)| {
            if let Some(activator) = entity.components.get::<Activator>()
              && let Some(id) = entity.components.get::<Id>()
              && not.activator_id == id.id
            {
              Some(activator.activation)
            } else {
              None
            }
          })
        {
          let activation = 1.0 - incoming_activation;
          (
            handle,
            Rc::new(Entity {
              handle,
              label: format!("not {}", activation),
              components: entity.components.with(Activator { activation }),
            }),
          )
        } else {
          (handle, Rc::clone(entity))
        }
      })
      .collect::<HashTrieMap<_, _>>();

    /* MARK: Locomotor behavior */
    entities.iter().for_each(|(_, entity)| {
      if let Some(locomotor) = entity.components.get::<Locomotor>()
        && let Some(activatable) = entity.components.get::<SimpleActivatable>()
        && let Some(joint) = impulse_joint_set.get_mut(locomotor.joint, true)
      {
        let prismatic = joint.data.as_prismatic_mut().unwrap();

        let prismatic_limits = prismatic.limits().unwrap();

        let prismatic_limit_magnitude = prismatic_limits.max - prismatic_limits.min;

        let target_ratio = activatable.activation * prismatic_limit_magnitude;

        let motor_position = if locomotor.reverse_direction {
          prismatic_limits.min + target_ratio
        } else {
          prismatic_limits.max - target_ratio
        };

        prismatic.set_motor_position(motor_position, 500.0, 400.0);
      }
    });

    /* MARK: Indicate destroyed entities */
    let destroyed_entities = entities
      .iter()
      .filter_map(|(&handle, entity)| {
        if entity.components.get::<Destroyed>().is_some() {
          Some((handle, Rc::clone(entity)))
        } else {
          None
        }
      })
      .collect::<HashTrieMap<_, _>>();

    /* MARK: Find all mount points in range */
    let mount_points_in_range = entities
      .iter()
      .flat_map(|(handle, entity)| {
        entity
          .components
          .get::<ChainMountArea>()
          .into_iter()
          .filter_map(|chain_mount_activation| {
            if !handle
              .intersecting_with_colliders(rigid_body_set, &narrow_phase)
              .is_empty()
            {
              Some(chain_mount_activation.target_mount_body)
            } else {
              None
            }
          })
      })
      .collect::<List<_>>();

    /* MARK: Step physics */
    physics_pipeline.step(
      &vector![0.0, 0.0],
      &self.integration_parameters,
      &mut island_manager,
      &mut broad_phase,
      &mut narrow_phase,
      rigid_body_set,
      &mut collider_set,
      &mut impulse_joint_set,
      &mut multibody_joint_set,
      &mut ccd_solver,
      &(),
      &(),
    );

    Rc::new(Self {
      rigid_body_set: rigid_body_set.clone(),
      collider_set,
      integration_parameters: self.integration_parameters,
      physics_pipeline: Rc::clone(&self.physics_pipeline),
      island_manager,
      broad_phase,
      narrow_phase,
      impulse_joint_set,
      multibody_joint_set,
      ccd_solver,
      player_handle: self.player_handle,
      entities,
      destroyed_entities,
      particles,
      new_mana_tanks,
      new_weapon_modules,
      new_abilities,
      frame_count: self.frame_count + 1,
      load_new_map,
      save_point_contact,
      save_point_contact_last_frame: self.save_point_contact,
      terminal_contact,
      terminal_contact_last_frame: self.terminal_contact.clone(),
      mount_points_in_range,
      incoming_mana,
      acquired_health_tanks,
      hitstop_frames_left: hitstop_frames,
    })
  }
  }

fn chain_entities_raw(direction: ChainDirection, override_direction: Option<ChainDirection>, override_length: Option<f32>, override_local_offset_to: Option<Vector2<f32>>, rigid_body_set: &mut RigidBodySet, collider_set: &mut ColliderSet, impulse_joint_set:  &mut ImpulseJointSet) -> HashMap<EntityHandle, Entity> {
  let entity1_handle = override_direction.unwrap_or(direction).from;
  let entity2_handle = override_direction.unwrap_or(direction).to;
  
      let entity1_translation = *rigid_body_set[entity1_handle].translation();
  let vector_to_entity2 = rigid_body_set[entity2_handle].translation() - entity1_translation;
  let target_length = override_length.unwrap_or(vector_to_entity2.magnitude());

      let num_chain_segments = (target_length / CHAIN_SEGMENT_LENGTH).floor();
      let initial_chain_segment_length = target_length % CHAIN_SEGMENT_LENGTH;

      let unit_to_mount_point = vector_to_entity2.normalize();

      let rotation_angle = -angle_from_vec(PhysicsVector::from_vec(unit_to_mount_point));

      let initial_chain_segment_shape = ColliderShape::cuboid(
        initial_chain_segment_length / 2.0,
        CHAIN_SEGMENT_HEIGHT / 2.0,
      );
        let initial_chain_segment_handle = rigid_body_set.insert(
          RigidBodyBuilder::dynamic()
            .translation(
              entity1_translation + (unit_to_mount_point * initial_chain_segment_length / 2.0),
            )
            .rotation(rotation_angle)
            .angular_damping(CHAIN_ANGULAR_DAMPING)
            .build(),
        );
        let initial_chain_segment_collider_handle = collider_set.insert_with_parent(
        ColliderBuilder::new(initial_chain_segment_shape).collision_groups(InteractionGroups {
          memberships: COLLISION_GROUP_CHAIN,
          filter: Group::empty(),
          ..Default::default()
        }),
        initial_chain_segment_handle,
        rigid_body_set,
      );


      let initial_chain_segment = (
        initial_chain_segment_handle,
        initial_chain_segment_collider_handle
      );

      let chain_segment_handles = (0..num_chain_segments as i32)
        .map(|chain_segment_index| {
          let chain_segment_handle = rigid_body_set.insert(
            RigidBodyBuilder::dynamic()
              .translation(
                entity1_translation
                  + (unit_to_mount_point
                    * (initial_chain_segment_length
                      + (CHAIN_SEGMENT_LENGTH * (chain_segment_index as f32 + 0.5)))),
              )
              .rotation(rotation_angle)
              .angular_damping(CHAIN_ANGULAR_DAMPING)
              .build(),
          );
          let collider_shape =
            ColliderShape::cuboid(CHAIN_SEGMENT_LENGTH / 2.0, CHAIN_SEGMENT_HEIGHT / 2.0);
          let collider_handle = collider_set.insert_with_parent(
            ColliderBuilder::new(collider_shape.clone()).collision_groups(InteractionGroups {
              memberships: COLLISION_GROUP_CHAIN,
              filter: Group::empty(),
              ..Default::default()
            }),
            chain_segment_handle,
            rigid_body_set,
          );
          (chain_segment_handle, collider_handle)
        })
        .collect::<List<_>>();

      impulse_joint_set.insert(
        entity1_handle,
        initial_chain_segment_handle,
        RevoluteJointBuilder::new()
          .local_anchor1(vector![0.0, 0.0].into())
          .local_anchor2(
            vector![
              -initial_chain_segment_length / 2.0,
              CHAIN_SEGMENT_HEIGHT / 2.0
            ]
            .into(),
          )
          .contacts_enabled(false)
          .build(),
        true,
      );

      let left_segment_anchor: OPoint<_, _> =
        vector![CHAIN_SEGMENT_LENGTH / 2.0, CHAIN_SEGMENT_HEIGHT / 2.0].into();

      let right_segment_anchor: OPoint<_, _> =
        vector![-CHAIN_SEGMENT_LENGTH / 2.0, CHAIN_SEGMENT_HEIGHT / 2.0].into();

      chain_segment_handles
        .first()
        .map(|(standard_segment_handle, _)| {
          impulse_joint_set.insert(
            initial_chain_segment_handle,
            *standard_segment_handle,
            RevoluteJointBuilder::new()
              .local_anchor1(
                vector![
                  initial_chain_segment_length / 2.0,
                  CHAIN_SEGMENT_HEIGHT / 2.0,
                ]
                .into(),
              )
              .local_anchor2(right_segment_anchor),
            //              .limits(CHAIN_SEGMENT_LIMITS),
            true,
          )
        });

      chain_segment_handles
        .iter()
        .reduce(|(segment_a_handle, _), segment_b| {
          impulse_joint_set.insert(
            *segment_a_handle,
            segment_b.0,
            RevoluteJointBuilder::new()
              .local_anchor1(left_segment_anchor)
              .local_anchor2(right_segment_anchor),
            //              .limits(CHAIN_SEGMENT_LIMITS),
            true,
          );
          segment_b
        });

      if let Some(last_segment_handle) = chain_segment_handles
        .push_front(initial_chain_segment)
        .last()
      {
        impulse_joint_set.insert(
          last_segment_handle.0,
          entity2_handle,
          RevoluteJointBuilder::new()
            .local_anchor1(left_segment_anchor)
            .local_anchor2(override_local_offset_to.unwrap_or(vector![0.0, 0.0]).into()),
          true,
        );
      };

      chain_segment_handles
        .push_front(initial_chain_segment)
        .iter()
        .map(|(handle, collider_handle)| {
          let handle = EntityHandle::RigidBody(*handle);
          (
            handle,
            Entity {
              handle,
              components: ComponentSet::new()
                .insert(ChainSegment { direction })
                .insert(SimpleSprite {
                  kind: sprite::Chain(*collider_handle),
                })
                .insert(OnDestroyEffect {
                  duration: 20,
                  effect_kind: effects::NoiseDissolve,
                }),
              label: "".to_string(),
            },
          )
        })
        .collect::<HashMap<_, _>>()
  }

fn chain_entities(direction: ChainDirection, override_direction: Option<ChainDirection>, override_length: Option<f32>, override_local_offset_to: Option<Vector2<f32>>, rigid_body_set: &mut RigidBodySet, collider_set: &mut ColliderSet, impulse_joint_set:  &mut ImpulseJointSet) -> HashMap<EntityHandle, Rc<Entity>> {
  chain_entities_raw(direction, override_direction, override_length, override_local_offset_to, rigid_body_set, collider_set, impulse_joint_set).into_iter().map(|(handle, entity)| (handle, Rc::new(entity))).collect::<HashMap<_, _>>()
}

enum AdjustChainOutput {
  NewSegments(HashMap<EntityHandle, Rc<Entity>>),
  DestroyedSegments(Vec<RigidBodyHandle>),
}
fn adjust_chain(direction: ChainDirection, chain_segments: Vec<RigidBodyHandle>, target_length: f32, max_increment: f32, rigid_body_set: &mut RigidBodySet, collider_set: &mut ColliderSet, impulse_joint_set:  &mut ImpulseJointSet) -> AdjustChainOutput {
  let chain_segments = chain_segments.iter().map(|handle| { let colliders = rigid_body_set[*handle].colliders(); if colliders.len() != 1 {panic!("Expected chain segment to have exactly 1 collider");} (*handle, colliders[0]) }).collect::<HashMap<_, _>>();

  let chain_segment_lengths = chain_segments.values().map(|collider_handle| (*collider_handle, collider_set[*collider_handle].shape().as_cuboid().expect("chain segment wasn't a cuboid").half_extents.x * 2.0)).collect::<HashMap<_, _>>();
  
  let cur_chain_length: f32 = chain_segment_lengths.values().sum();
  let total_diff = target_length - cur_chain_length;

  println!("adjusting, len {} diff {} num {}", cur_chain_length, total_diff, chain_segments.len());

  let capped_change = if total_diff > 0.0 { total_diff.min(max_increment) } else { total_diff.max(-max_increment) };
  println!("change this tick {}", capped_change);

  if capped_change.abs() < 0.001 { return AdjustChainOutput::DestroyedSegments(vec![]); }
  
  let (first_segment_handle, first_segment_joint_handle) = {
    let eligible_handles = impulse_joint_set.attached_joints(direction.from).filter_map(|(rb_handle1, rb_handle2, joint_handle, _)| {
      let other_handle = if rb_handle1 == direction.from {rb_handle2} else {rb_handle1};
      if chain_segments.contains_key(&other_handle) {
        Some((other_handle, joint_handle))
      } else {None}
    }).collect_vec();
    if eligible_handles.len() != 1 {panic!("Expected exactly 1 chain segment to share a joint with direction.from, found {}", eligible_handles.len())}
    eligible_handles[0]
  };
  let first_segment_length = chain_segment_lengths[&chain_segments[&first_segment_handle]];


  
  if capped_change > 0.0 {
    let first_segment_new_length = (first_segment_length + capped_change).min(CHAIN_SEGMENT_LENGTH);

    collider_set[chain_segments[&first_segment_handle]].set_shape(SharedShape::new(Cuboid {half_extents: vector![first_segment_new_length / 2.0, CHAIN_SEGMENT_HEIGHT / 2.0]}));
      impulse_joint_set.get_mut(first_segment_joint_handle, true).unwrap().data.set_local_anchor2(     vector![
                  -first_segment_new_length / 2.0,
                  CHAIN_SEGMENT_HEIGHT / 2.0,
                ].into()
      );

    let first_segment_joints = impulse_joint_set.attached_joints(first_segment_handle).map(|(_, _, joint_handle, _)| joint_handle).collect_tuple::<(_, _)>().expect("Should be exactly 2 joints for chain segment");
    let other_joint = if first_segment_joints.0 == first_segment_joint_handle {first_segment_joints.1} else {first_segment_joints.0};
      impulse_joint_set.get_mut(other_joint, true).unwrap().data.set_local_anchor1(     vector![
                  first_segment_new_length / 2.0,
                  CHAIN_SEGMENT_HEIGHT / 2.0,
                ].into()
      );
    
    let first_segment_growth = first_segment_new_length - first_segment_length;
    let remaining_growth = capped_change - first_segment_growth;

    println!("first segment new length: {}", first_segment_new_length);
    println!("growth: first {} remaining {}", first_segment_growth, remaining_growth);

    if remaining_growth <= 0.00001 {
      return AdjustChainOutput::DestroyedSegments(vec![]);
    }

    println!("=========adding new segments========");

    impulse_joint_set.remove(first_segment_joint_handle, true);
    let new_segments = chain_entities(direction, Some(ChainDirection { from: direction.from, to: first_segment_handle }), Some(remaining_growth), Some(vector![-CHAIN_SEGMENT_LENGTH / 2.0, 0.0]), rigid_body_set, collider_set, impulse_joint_set);
    
    AdjustChainOutput::NewSegments(new_segments)
  } else {
    let first_segment_new_length = (first_segment_length + capped_change).max(CHAIN_SEGMENT_LENGTH * 0.1);

    if first_segment_new_length > CHAIN_SEGMENT_LENGTH * 0.1 {
      println!("first segment new length {}", first_segment_new_length);
          collider_set[chain_segments[&first_segment_handle]].set_shape(SharedShape::new(Cuboid {half_extents: vector![first_segment_new_length / 2.0, CHAIN_SEGMENT_HEIGHT / 2.0]}));
      impulse_joint_set.get_mut(first_segment_joint_handle, true).unwrap().data.set_local_anchor2(     vector![
                  -first_segment_new_length / 2.0,
                  CHAIN_SEGMENT_HEIGHT / 2.0,
                ].into()
      );

      let first_segment_joints = impulse_joint_set.attached_joints(first_segment_handle).map(|(_, _, joint_handle, _)| joint_handle).collect_tuple::<(_, _)>().expect("Should be exactly 2 joints for chain segment");
      let other_joint = if first_segment_joints.0 == first_segment_joint_handle {first_segment_joints.1} else {first_segment_joints.0};
      impulse_joint_set.get_mut(other_joint, true).unwrap().data.set_local_anchor1(     vector![
                  first_segment_new_length / 2.0,
                  CHAIN_SEGMENT_HEIGHT / 2.0,
                ].into()
      );

      return AdjustChainOutput::DestroyedSegments(vec![]);
    }

    let remaining_length = capped_change + first_segment_length;
    let num_segments_removed = (remaining_length / CHAIN_SEGMENT_LENGTH).floor() as usize;

    let removed_segments = (0..num_segments_removed+1).fold(list![(first_segment_joint_handle, first_segment_handle)], |prev, _| {
      let (prev_joint, prev_handle) = prev.first().unwrap();

      let prev_segment_joints = impulse_joint_set.attached_joints(*prev_handle).map(|(_, _, joint_handle, _)| joint_handle).collect_tuple::<(_, _)>().expect("Should be exactly 2 joints for chain segment");
      let next_joint_handle = if prev_segment_joints.0 == *prev_joint {prev_segment_joints.1} else {prev_segment_joints.0};

      let next_joint = impulse_joint_set.get(next_joint_handle).unwrap();

      let next_handle = if next_joint.body1 == *prev_handle { next_joint.body2 } else {next_joint.body1};

      prev.push_front((next_joint_handle, next_handle))
    });

    let (new_first_joint, new_first_segment) = removed_segments.first().unwrap();
    let removed_segments = removed_segments.drop_first().unwrap().iter().map(|(_, handle)| *handle).collect_vec();
    
    let new_first_segment_new_length = CHAIN_SEGMENT_LENGTH - (remaining_length + (num_segments_removed as f32 * CHAIN_SEGMENT_LENGTH));

          collider_set[chain_segments[new_first_segment]].set_shape(SharedShape::new(Cuboid {half_extents: vector![new_first_segment_new_length / 2.0, CHAIN_SEGMENT_HEIGHT / 2.0]}));

      let new_first_segment_joints = impulse_joint_set.attached_joints(*new_first_segment).map(|(_, _, joint_handle, _)| joint_handle).collect_tuple::<(_, _)>().expect("Should be exactly 2 joints for chain segment");
      let other_joint = if new_first_segment_joints.0 == *new_first_joint {new_first_segment_joints.1} else {new_first_segment_joints.0};
      impulse_joint_set.get_mut(other_joint, true).unwrap().data.set_local_anchor1(     vector![
                  new_first_segment_new_length / 2.0,
                  CHAIN_SEGMENT_HEIGHT / 2.0,
                ].into()
      );

    println!("removed {}", removed_segments.len());
    if removed_segments.len() > 0 {
    impulse_joint_set.insert(
      direction.from,
      *new_first_segment,
        RevoluteJointBuilder::new()
          .local_anchor1(vector![0.0, 0.0].into())
          .local_anchor2(
            vector![
              -new_first_segment_new_length / 2.0,
              CHAIN_SEGMENT_HEIGHT / 2.0
            ]
            .into(),
          )
          .contacts_enabled(false)
          .build(),
        true,
    );
    }

    AdjustChainOutput::DestroyedSegments(removed_segments)
  }
}
  

fn player_movement_impulse(
  controls_system: Rc<ControlsSystem<GameInput>>,
  player: &RigidBody,
) -> Vector<f32> {
  let attempted_acceleration =
    controls_system.left_stick.into_vec() * BALANCING.player.acceleration_mod * player.mass();
  let player_velocity = player.linvel();

  let safe_acceleration_x = if attempted_acceleration.x == 0.0
    || attempted_acceleration.x.signum() != player_velocity.x.signum()
    || player_velocity.x.abs() < PLAYER_SPEED_LIMIT
  {
    attempted_acceleration.x
  } else {
    0.0
  };

  let safe_acceleration_y = if attempted_acceleration.y == 0.0
    || attempted_acceleration.y.signum() != player_velocity.y.signum()
    || player_velocity.y.abs() < PLAYER_SPEED_LIMIT
  {
    attempted_acceleration.y
  } else {
    0.0
  };

  vector![safe_acceleration_x, safe_acceleration_y]
}

fn max_health_to_hitstop_frames(max_health: f32) -> i32 {
  if max_health < 15.0 {
    2
  } else if max_health < 30.0 {
    5
  } else if max_health < 50.0 {
    10
  } else if max_health < 100.0 {
    15
  } else if max_health < 1000.0 {
    20
  } else {
    80
  }
}

type HitstopEntitiesTuple = (i32, HashTrieMap<EntityHandle, Rc<Entity>>);

const DETERIORATION_STEP_FREQ: i32 = 60;
const DETERIORATION_DAMAGE_PERCENT: f32 = 0.06;
const WEAKNESS_INTENSITY: f32 = 0.7;
const VULNERABLE_INTENSITY: f32 = 1.3;

fn fold_damageable_damage_taken(
  rigid_body_set: &RigidBodySet,
  narrow_phase: &NarrowPhase,
  collider_set: &ColliderSet,
  entities: &HashTrieMap<EntityHandle, Rc<Entity>>,
) -> impl Fn(HitstopEntitiesTuple, (&EntityHandle, &Rc<Entity>)) -> HitstopEntitiesTuple {
  |(temp_hitstop, temp_entities), (handle, entity): (&EntityHandle, &Rc<Entity>)| {
    let (hitstop_frames, entity) = {
      let damageable = entity.components.get::<Damageable>();

      if let Some(damageable) = damageable {
        if damageable.current_hitstun > 0.0 {
          (
            0,
            Rc::new(Entity {
              components: entity.components.with(Damageable {
                current_hitstun: damageable.current_hitstun - 1.0,
                damaged: false,
                ..(*damageable).clone()
              }),
              ..entity.as_ref().clone()
            }),
          )
        } else {
          let colliding_damager_entities = damageable
            .hurtboxes
            .iter()
            .flat_map(|hurtbox| {
              EntityHandle::Collider(*hurtbox)
                .intersecting_with_colliders(rigid_body_set, narrow_phase)
                .into_iter()
                .flat_map(|&collider_handle| {
                  collider_set[collider_handle]
                    .parent()
                    .and_then(|rigid_body_handle| {
                      entities.get(&EntityHandle::RigidBody(rigid_body_handle))
                    })
                    .and_then(|entity| {
                      if let Some(damager) = entity.components.get::<Damager>()
                        && damager.hitboxes.contains(&collider_handle)
                      {
                        Some((
                          damager,
                          entity.handle,
                          entity.components.get::<Damageable>(),
                        ))
                      } else {
                        None
                      }
                    })
                })
                .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();

          let (incoming_damage, visited_damagers) = colliding_damager_entities.iter().fold(
            (0.0, HashTrieSet::new()),
            |(sum, visited_damagers), (damager, handle, maybe_damageable)| {
              let weakness_modifier = maybe_damageable
                .as_ref()
                .map(|damageable| {
                  WEAKNESS_INTENSITY
                    .powi(damageable.get_applied_status_effect_count(StatusEffect::Weakness) as i32)
                })
                .unwrap_or(1.0);

              let incoming_damage = if damageable.visited_damagers.contains(handle) {
                0.0
              } else {
                sum + (damager.damage * weakness_modifier)
              };

              (incoming_damage, visited_damagers.insert(*handle))
            },
          );

          let num_active_deterioration_effects = damageable
            .applied_status_effects
            .iter()
            .filter(|(status_effect, steps_left)| {
              *status_effect == StatusEffect::Deteriorate
                && steps_left % DETERIORATION_STEP_FREQ == 0
            })
            .count() as f32;
          let incoming_deterioration_damage =
            num_active_deterioration_effects * DETERIORATION_DAMAGE_PERCENT * damageable.max_health;
          let incoming_damage = incoming_damage + incoming_deterioration_damage;

          let num_vulnerable_effects =
            damageable.get_applied_status_effect_count(StatusEffect::Vulnerable);
          let vulnerable_modifier = VULNERABLE_INTENSITY.powi(num_vulnerable_effects as i32);
          let incoming_damage = incoming_damage * vulnerable_modifier;

          let building_status_effects = colliding_damager_entities
            .iter()
            .flat_map(|(damager, _, _)| damager.status_effects.iter())
            .fold(
              damageable.building_status_effects.clone(),
              |building_status_effects, (status_effect, application_amount)| {
                let existing_applied_amount = building_status_effects
                  .get(status_effect)
                  .copied()
                  .unwrap_or(0.0);

                let new_applied_amount = existing_applied_amount + application_amount;

                building_status_effects.insert(*status_effect, new_applied_amount)
              },
            );

          if incoming_damage == 0.0 {
            (
              0,
              Rc::new(Entity {
                components: entity.components.with(Damageable {
                  current_hitstun: (damageable.current_hitstun - 1.0).max(0.0),
                  damaged: false,
                  building_status_effects,
                  visited_damagers,
                  ..(*damageable).clone()
                }),
                ..entity.as_ref().clone()
              }),
            )
          } else {
            let hitstop_frames = if damageable.health - incoming_damage > 0.0 {
              0
            } else {
              max_health_to_hitstop_frames(damageable.max_health)
            };

            (
              hitstop_frames,
              Rc::new(Entity {
                components: entity.components.with(Damageable {
                  health: damageable.health - incoming_damage,
                  current_hitstun: damageable.max_hitstun,
                  damaged: true,
                  building_status_effects,
                  visited_damagers,
                  ..(*damageable).clone()
                }),
                ..entity.as_ref().clone()
              }),
            )
          }
        }
      } else {
        (0, Rc::clone(entity))
      }
    };
    let new_entities = temp_entities.insert(*handle, entity);

    (hitstop_frames.max(temp_hitstop), new_entities)
  }
}

fn spawn_explosion(
  translation: Vector<f32>,
  explosion: &ExplodeOnCollision,
  collider_set: &mut ColliderSet,
  rigid_body_set: &mut RigidBodySet,
  frame_count: i64,
) -> Entity {
  let rigid_body_handle =
    rigid_body_set.insert(RigidBodyBuilder::dynamic().translation(translation));
  let hitbox_handle = collider_set.insert_with_parent(
    ColliderBuilder::ball(explosion.radius)
      .collision_groups(explosion.interaction_groups)
      .enabled(true)
      .sensor(true),
    rigid_body_handle,
    rigid_body_set,
  );

  Entity {
    handle: EntityHandle::RigidBody(rigid_body_handle),
    components: ComponentSet::new()
      .insert(Damager {
        damage: explosion.damage,
        hitboxes: vec![hitbox_handle],
        ..Default::default()
      })
      .insert(GravitySource {
        strength: explosion.strength,
        activator_id: None,
      })
      .insert(DestroyAfterFrames {
        last_frame_count: frame_count + BALANCING.graphics_config.explosion_frames,
      })
      .insert(SimpleSprite {
        kind: sprite::Explosion(
          easing::linear()
            .scale(BALANCING.graphics_config.explosion_frames as f32)
            .offset(frame_count as f32 + 2.0),
        ),
      }),
    label: "boom".to_string(),
  }
}

pub fn absolute_angle(v: &Vector2<f32>) -> f32 {
  v.angle(&vector![1.0, 0.0]) * if v.y > 0.0 { 1.0 } else { -1.0 }
}
