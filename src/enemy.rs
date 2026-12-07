use std::{f32::consts::PI, rc::Rc};

use itertools::Itertools;
use macroquad::{prelude::rand, rand::RandGenerator};
use rapier2d::{na::Vector2, prelude::*};

use rpds::{List, list};

use crate::{
  GameInput, SystemDeps,
  balance::BALANCING,
  combat::{Beam, Projectile, WeaponOutput, WeaponOutputKind, distance_projection_physics},
  controls::angle_from_vec,
  easing::{self, ease_in_out_sine},
  ecs::{ComponentSet, Damageable, Enemy, Entity, EntityHandle, SimpleSprite, StatusEffect},
  load_map::{
    ENEMY_PROJECTILE_INTERACTION_GROUPS, EnemySpawn, EnemySpawnEnemy, RAYCAST_INTERACTION_GROUPS,
  },
  physics::{PhysicsSystem, absolute_angle},
  sprite,
  system::{GetDeps, System},
  system_deps,
  units::{PhysicsVector, UnitConvert2, vec_zero},
};

#[derive(Clone)]
pub struct EnemyDecisionEnemySpawn {
  pub enemy_spawn: EnemySpawn,
  pub initial_force: Vector2<f32>,
}

#[derive(Clone)]
pub struct EnemyDecision {
  pub handle: RigidBodyHandle,
  pub weapon_outputs: Vec<WeaponOutput>,
  pub movement_force: Vector2<f32>,
  pub movement_vel: Option<Vector2<f32>>,
  pub angvel: Option<f32>,
  pub enemy: Enemy,
  pub enemies_to_spawn: Vec<EnemyDecisionEnemySpawn>,
  pub colliders_sensor: bool,
  pub hitboxes_disabled: bool,
  pub attach_chain_mount_points: Vec<RigidBodyHandle>,
  pub detach_chain_mount_points: Vec<RigidBodyHandle>,
  pub adjust_chains: Vec<(RigidBodyHandle, f32, f32)>,
}

#[derive(Clone)]
pub struct FramesLeft(pub i32);

impl EnemyDecision {
  pub fn default(handle: RigidBodyHandle, enemy: Enemy) -> Self {
    Self {
      handle,
      enemy,
      angvel: None,
      enemies_to_spawn: vec![],
      movement_force: vec_zero(),
      movement_vel: None,
      weapon_outputs: vec![],
      colliders_sensor: false,
      hitboxes_disabled: false,
      attach_chain_mount_points: vec![],
      detach_chain_mount_points: vec![],
      adjust_chains: vec![],
    }
  }
}

#[derive(Clone)]
pub struct EnemySystem {
  pub decisions: Vec<EnemyDecision>,
}

impl System for EnemySystem {
  type Input = GameInput;
  type LDeps = SystemDeps!(PhysicsSystem);

  fn start<
    ProcessSystems: Clone + frunk::prelude::HList + frunk::hlist::Sculptor<Self::Deps, Indices> + 'static,
    Indices,
  >(
    _ctx: Rc<crate::system::ProcessContext<Self::Input, ProcessSystems>>,
  ) -> Rc<Self>
  where
    Self: Sized,
  {
    Rc::new(Self {
      decisions: Vec::new(),
    })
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
    let system_deps!(physics_system) = Self::LDeps::get_deps(&ctx);

    let rng = RandGenerator::new();
    rng.srand(physics_system.frame_count as u64);

    let query_pipeline = physics_system.broad_phase.as_query_pipeline(
      physics_system.narrow_phase.query_dispatcher(),
      &physics_system.rigid_body_set,
      &physics_system.collider_set,
      QueryFilter::default().groups(RAYCAST_INTERACTION_GROUPS),
    );

    let enemy_behavior = enemy_behavior_generator(
      physics_system.player_handle,
      &physics_system,
      &query_pipeline,
      &rng,
    );

    let decisions = physics_system
      .entities
      .iter()
      .filter_map(enemy_behavior)
      .collect::<Vec<_>>();

    Rc::new(Self { decisions })
  }
}

fn enemy_behavior_generator(
  player_handle: RigidBodyHandle,
  physics_system: &PhysicsSystem,
  query_pipeline: &QueryPipeline,
  rng: &RandGenerator,
) -> impl Fn((&EntityHandle, &Rc<Entity>)) -> Option<EnemyDecision> {
  let rigid_body_set = &physics_system.rigid_body_set;
  let collider_set = &physics_system.collider_set;
  let narrow_phase = &physics_system.narrow_phase;
  let player_translation = rigid_body_set[player_handle].translation();

  move |(&handle, entity)| {
    if let EntityHandle::RigidBody(handle) = handle {
      entity
        .components
        .get::<Enemy>()
        .map(|enemy| match enemy.as_ref() {
          Enemy::Goblin(goblin) => goblin.behavior(
            handle,
            player_handle,
            rigid_body_set,
            collider_set,
            query_pipeline,
          ),
          Enemy::Imp(imp) => imp.behavior(
            handle,
            player_handle,
            rigid_body_set,
            collider_set,
            query_pipeline,
            rng,
          ),
          Enemy::Aranea(aranea) => {
            let damageable = entity.components.get::<Damageable>().unwrap();
            aranea.behavior(
              handle,
              &damageable,
              player_translation,
              collider_set,
              rigid_body_set,
              narrow_phase,
            )
          }
          Enemy::AraneaQueen(aranea_queen) => {
            let damageable = entity.components.get::<Damageable>().unwrap();
            aranea_queen.behavior(
              handle,
              &damageable,
              player_translation,
              collider_set,
              rigid_body_set,
              narrow_phase,
              rng,
              query_pipeline,
            )
          }
          Enemy::Dangler(dangler) => dangler.behavior(handle, physics_system, query_pipeline),
          Enemy::Defender(defender) => defender.behavior(
            handle,
            player_handle,
            player_translation,
            collider_set,
            rigid_body_set,
            query_pipeline,
          ),
          Enemy::DefenderPrime(defender_prime) => defender_prime.behavior(
            handle,
            rng,
            rigid_body_set,
            player_handle,
            query_pipeline,
            collider_set,
          ),
          Enemy::Seeker(seeker) => seeker.behavior(handle, player_translation, rigid_body_set),
          Enemy::SeekerGenerator(seeker_generator) => {
            seeker_generator.behavior(handle, player_translation, rigid_body_set)
          }
          Enemy::Sniper(sniper) => sniper.behavior(
            handle,
            player_handle,
            collider_set,
            rigid_body_set,
            query_pipeline,
          ),
          Enemy::SniperGenerator(sniper_generator) => sniper_generator.behavior(
            handle,
            player_handle,
            collider_set,
            rigid_body_set,
            query_pipeline,
            rng,
          ),
          Enemy::LaserGate(laser_gate) => laser_gate.behavior(handle, rigid_body_set),
        })
    } else {
      None
    }
  }
}

#[derive(Clone, Copy)]
pub enum EnemyGoblinState {
  Idle,
  Lunging(i32),
  Slowing(i32),
  Recovering(i32),
}

impl EnemyGoblinState {
  pub fn initial() -> Self {
    Self::Idle
  }
}

#[derive(Clone, Copy)]
pub struct EnemyGoblin {
  pub state: EnemyGoblinState,
}

impl EnemyGoblin {
  pub fn behavior(
    &self,
    handle: RigidBodyHandle,
    player_handle: RigidBodyHandle,
    rigid_body_set: &RigidBodySet,
    collider_set: &ColliderSet,
    query_pipeline: &QueryPipeline,
  ) -> EnemyDecision {
    match self.state {
      EnemyGoblinState::Idle => {
        let player_translation = rigid_body_set[player_handle].translation();
        let self_rigid_body = &rigid_body_set[handle];

        if detect_player_los(
          rigid_body_set,
          player_handle,
          handle,
          query_pipeline,
          collider_set,
        ) {
          let self_translation = self_rigid_body.translation();
          let vector_to_player = player_translation - self_translation;

          let movement_force = vector_to_player.normalize()
            * BALANCING.enemies.goblin.lunge_force
            * rigid_body_set[handle].mass();

          let lunge_distance = vector_to_player
            .magnitude()
            .min(BALANCING.enemies.goblin.max_lunge_distance);

          let lunge_frames =
            (lunge_distance / (BALANCING.enemies.goblin.lunge_force) * 60.0) as i32;

          EnemyDecision {
            movement_force,
            angvel: Some(BALANCING.enemies.goblin.lunge_angvel),
            ..EnemyDecision::default(
              handle,
              Enemy::Goblin(Self {
                state: EnemyGoblinState::Lunging(lunge_frames),
              }),
            )
          }
        } else {
          EnemyDecision {
            ..EnemyDecision::default(
              handle,
              Enemy::Goblin(Self {
                state: EnemyGoblinState::Idle,
              }),
            )
          }
        }
      }
      EnemyGoblinState::Lunging(remaining_frames) => {
        if remaining_frames > 0 {
          EnemyDecision {
            ..EnemyDecision::default(
              handle,
              Enemy::Goblin(Self {
                state: EnemyGoblinState::Lunging(remaining_frames - 1),
              }),
            )
          }
        } else {
          EnemyDecision {
            ..EnemyDecision::default(
              handle,
              Enemy::Goblin(Self {
                state: EnemyGoblinState::Slowing(BALANCING.enemies.goblin.slowing_frames),
              }),
            )
          }
        }
      }
      EnemyGoblinState::Slowing(remaining_frames) => {
        let linvel = rigid_body_set[handle].linvel();
        if remaining_frames > 0 && linvel.magnitude() > 0.0 {
          EnemyDecision {
            movement_force: -linvel.normalize()
              * BALANCING.enemies.goblin.slowing_force()
              * rigid_body_set[handle].mass(),
            angvel: Some(
              (ease_in_out_sine() * BALANCING.enemies.goblin.lunge_angvel)
                .at(remaining_frames as f32 / BALANCING.enemies.goblin.slowing_frames as f32),
            ),
            ..EnemyDecision::default(
              handle,
              Enemy::Goblin(Self {
                state: EnemyGoblinState::Slowing(remaining_frames - 1),
              }),
            )
          }
        } else {
          EnemyDecision {
            ..EnemyDecision::default(
              handle,
              Enemy::Goblin(Self {
                state: EnemyGoblinState::Recovering(BALANCING.enemies.goblin.recovering_frames),
              }),
            )
          }
        }
      }
      EnemyGoblinState::Recovering(remaining_frames) => {
        if remaining_frames > 0 {
          EnemyDecision {
            ..EnemyDecision::default(
              handle,
              Enemy::Goblin(Self {
                state: EnemyGoblinState::Recovering(remaining_frames - 1),
              }),
            )
          }
        } else {
          EnemyDecision {
            ..EnemyDecision::default(
              handle,
              Enemy::Goblin(Self {
                state: EnemyGoblinState::Idle,
              }),
            )
          }
        }
      }
    }
  }
}

#[derive(Clone)]
pub enum EnemyImpState {
  Idle,
  Shooting,
  ShootingCooldown(i32),
  Moving(i32, Vector2<f32>),
}

impl EnemyImpState {
  pub fn initial() -> Self {
    Self::Idle
  }
}

#[derive(Clone)]
pub struct EnemyImp {
  pub state: EnemyImpState,
}

impl EnemyImp {
  pub fn behavior(
    &self,
    handle: RigidBodyHandle,
    player_handle: RigidBodyHandle,
    rigid_body_set: &RigidBodySet,
    collider_set: &ColliderSet,
    query_pipeline: &QueryPipeline,
    rng: &RandGenerator,
  ) -> EnemyDecision {
    let player_translation = rigid_body_set[player_handle].translation();
    let self_rigid_body = &rigid_body_set[handle];
    let movement_force = stop_linvel(BALANCING.enemies.imp.move_force, self_rigid_body);
    match self.state {
      EnemyImpState::Idle => {
        let self_translation = self_rigid_body.translation();

        let direction_to_player = player_translation - self_translation;

        if let Some((reached_handle, _)) = query_pipeline.cast_ray(
          &Ray::new((*self_translation).into(), direction_to_player),
          BALANCING.enemies.imp.aggro_range,
          true,
        ) && let Some(reached_parent_handle) = collider_set[reached_handle].parent()
          && reached_parent_handle == player_handle
        {
          EnemyDecision {
            movement_force,
            ..EnemyDecision::default(
              handle,
              Enemy::Imp(Self {
                state: EnemyImpState::Shooting,
              }),
            )
          }
        } else {
          EnemyDecision {
            movement_force,
            ..EnemyDecision::default(
              handle,
              Enemy::Imp(Self {
                state: EnemyImpState::Idle,
              }),
            )
          }
        }
      }
      EnemyImpState::Shooting => EnemyDecision {
        weapon_outputs: {
          let base_impulse_angle = angle_from_vec(PhysicsVector::from_vec(
            player_translation - rigid_body_set[handle].translation(),
          ));

          let impulses = [
            base_impulse_angle,
            base_impulse_angle + PI / 6.0,
            base_impulse_angle - PI / 6.0,
          ];

          impulses
            .iter()
            .map(|&angle| WeaponOutput {
              damage: BALANCING.enemies.imp.projectile_damage,
              component_set: ComponentSet::new().insert(SimpleSprite {
                kind: sprite::ImpProjectile,
              }),
              ..WeaponOutput::default(WeaponOutputKind::Projectile(Projectile {
                initial_impulse: distance_projection_physics(
                  angle,
                  BALANCING.enemies.imp.projectile_speed,
                ),
                ..Projectile::default(
                  ColliderBuilder::ball(0.2)
                    .collision_groups(ENEMY_PROJECTILE_INTERACTION_GROUPS)
                    .build(),
                )
              }))
            })
            .collect()
        },
        ..EnemyDecision::default(
          handle,
          Enemy::Imp(Self {
            state: EnemyImpState::ShootingCooldown(
              BALANCING.enemies.imp.shooting_cooldown_initial_frames,
            ),
          }),
        )
      },
      EnemyImpState::ShootingCooldown(frames_left) => {
        if frames_left > 0 {
          EnemyDecision {
            movement_force,
            ..EnemyDecision::default(
              handle,
              Enemy::Imp(Self {
                state: EnemyImpState::ShootingCooldown(frames_left - 1),
              }),
            )
          }
        } else {
          EnemyDecision {
            movement_force,
            ..EnemyDecision::default(
              handle,
              Enemy::Imp(Self {
                state: EnemyImpState::Moving(
                  BALANCING.enemies.imp.moving_initial_frames,
                  vector![rng.gen_range(-1.0, 1.0), rng.gen_range(-1.0, 1.0)].normalize()
                    * BALANCING.enemies.imp.move_distance,
                ),
              }),
            )
          }
        }
      }
      EnemyImpState::Moving(frames_left, direction) => {
        if frames_left > 0 {
          let ease = easing::ease_in_out_sine_ddt2()
            * (direction / BALANCING.enemies.imp.moving_initial_frames as f32)
            * self_rigid_body.mass();
          let x = 1.0 - frames_left as f32 / BALANCING.enemies.imp.moving_initial_frames as f32;
          let movement_force = ease.at(x);

          EnemyDecision {
            movement_force,
            ..EnemyDecision::default(
              handle,
              Enemy::Imp(Self {
                state: EnemyImpState::Moving(frames_left - 1, direction),
              }),
            )
          }
        } else {
          EnemyDecision {
            movement_force,
            ..EnemyDecision::default(
              handle,
              Enemy::Imp(Self {
                state: EnemyImpState::Idle,
              }),
            )
          }
        }
      }
    }
  }
}

#[derive(Clone)]
pub enum EnemyAraneaState {
  Idle,
  Detaching(i32, Vector2<f32>, i32),
  Launching(i32),
  Stopping(i32),
  Shooting,
  Cooldown(i32),
}

#[derive(Clone)]
pub struct EnemyAranea {
  pub state: EnemyAraneaState,
  pub egg_handle: ColliderHandle,
}

impl EnemyAranea {
  pub fn new(egg_handle: ColliderHandle) -> Self {
    Self {
      state: EnemyAraneaState::Idle,
      egg_handle,
    }
  }

  pub fn behavior(
    &self,
    handle: RigidBodyHandle,
    damageable: &Damageable,
    player_translation: &Vector2<f32>,
    collider_set: &ColliderSet,
    rigid_body_set: &RigidBodySet,
    narrow_phase: &NarrowPhase,
  ) -> EnemyDecision {
    let self_rigid_body = &rigid_body_set[handle];
    let movement_force = stop_linvel(BALANCING.enemies.aranea.hold_force, self_rigid_body);
    match self.state {
      EnemyAraneaState::Idle => {
        if narrow_phase
          .intersection_pairs_with(self.egg_handle)
          .any(|(_, _, colliding)| colliding)
          || damageable.health < damageable.max_health
        {
          let self_translation = self_rigid_body.translation();

          let egg_translation = collider_set[self.egg_handle].translation();
          let vector_to_egg = egg_translation - self_translation;

          let movement_force = vector_to_egg.normalize()
            * BALANCING.enemies.aranea.launch_force
            * self_rigid_body.mass();

          let launch_frames = (vector_to_egg.magnitude()
            / (movement_force.magnitude() / self_rigid_body.mass())
            * 60.0) as i32;

          EnemyDecision {
            ..EnemyDecision::default(
              handle,
              Enemy::Aranea(Self {
                egg_handle: self.egg_handle,
                state: EnemyAraneaState::Detaching(
                  BALANCING.enemies.aranea.detaching_initial_frames,
                  movement_force,
                  launch_frames,
                ),
              }),
            )
          }
        } else {
          EnemyDecision {
            colliders_sensor: true,
            hitboxes_disabled: true,
            movement_force,
            ..EnemyDecision::default(
              handle,
              Enemy::Aranea(Self {
                egg_handle: self.egg_handle,
                state: EnemyAraneaState::Idle,
              }),
            )
          }
        }
      }
      EnemyAraneaState::Detaching(frames_left, movement_force, launch_frames) => {
        if frames_left > 0 {
          EnemyDecision {
            ..EnemyDecision::default(
              handle,
              Enemy::Aranea(Self {
                egg_handle: self.egg_handle,
                state: EnemyAraneaState::Detaching(frames_left - 1, movement_force, launch_frames),
              }),
            )
          }
        } else {
          EnemyDecision {
            movement_force,
            ..EnemyDecision::default(
              handle,
              Enemy::Aranea(Self {
                egg_handle: self.egg_handle,
                state: EnemyAraneaState::Launching(launch_frames),
              }),
            )
          }
        }
      }
      EnemyAraneaState::Launching(frames_left) => {
        if frames_left > 0 {
          EnemyDecision {
            ..EnemyDecision::default(
              handle,
              Enemy::Aranea(Self {
                egg_handle: self.egg_handle,
                state: EnemyAraneaState::Launching(frames_left - 1),
              }),
            )
          }
        } else {
          EnemyDecision {
            ..EnemyDecision::default(
              handle,
              Enemy::Aranea(Self {
                egg_handle: self.egg_handle,
                state: EnemyAraneaState::Stopping(BALANCING.enemies.aranea.stopping_frames),
              }),
            )
          }
        }
      }
      EnemyAraneaState::Stopping(frames_left) => {
        if frames_left > 0 {
          EnemyDecision {
            movement_force: self_rigid_body.linvel()
              * -1.0
              * BALANCING.enemies.aranea.stopping_force(),
            ..EnemyDecision::default(
              handle,
              Enemy::Aranea(Self {
                egg_handle: self.egg_handle,
                state: EnemyAraneaState::Stopping(frames_left - 1),
              }),
            )
          }
        } else {
          EnemyDecision {
            movement_force: self_rigid_body.linvel()
              * -1.0
              * BALANCING.enemies.aranea.stopping_force(),
            ..EnemyDecision::default(
              handle,
              Enemy::Aranea(Self {
                egg_handle: self.egg_handle,
                state: EnemyAraneaState::Cooldown(BALANCING.enemies.aranea.cooldown_initial_frames),
              }),
            )
          }
        }
      }
      EnemyAraneaState::Cooldown(frames_left) => {
        if frames_left > 0 {
          EnemyDecision {
            angvel: Some(0.0),
            movement_force,
            ..EnemyDecision::default(
              handle,
              Enemy::Aranea(Self {
                egg_handle: self.egg_handle,
                state: EnemyAraneaState::Cooldown(frames_left - 1),
              }),
            )
          }
        } else {
          EnemyDecision {
            angvel: Some(0.0),
            movement_force,
            ..EnemyDecision::default(
              handle,
              Enemy::Aranea(Self {
                egg_handle: self.egg_handle,
                state: EnemyAraneaState::Shooting,
              }),
            )
          }
        }
      }
      EnemyAraneaState::Shooting => {
        let self_translation = self_rigid_body.translation();

        let vector_to_player = player_translation - self_translation;

        let shooting_force = vector_to_player.normalize() * BALANCING.enemies.aranea.shooting_force;

        let weapon_output = WeaponOutput {
          damage: BALANCING.enemies.aranea.projectile_damage,
          component_set: ComponentSet::new().insert(SimpleSprite {
            kind: sprite::ImpProjectile,
          }),
          ..WeaponOutput::default(WeaponOutputKind::Projectile(Projectile {
            initial_impulse: PhysicsVector::from_vec(shooting_force),
            ..Projectile::default(
              ColliderBuilder::ball(0.2)
                .collision_groups(ENEMY_PROJECTILE_INTERACTION_GROUPS)
                .build(),
            )
          }))
        };

        EnemyDecision {
          angvel: Some(0.0),
          weapon_outputs: vec![weapon_output],
          ..EnemyDecision::default(
            handle,
            Enemy::Aranea(Self {
              egg_handle: self.egg_handle,
              state: EnemyAraneaState::Cooldown(BALANCING.enemies.aranea.cooldown_initial_frames),
            }),
          )
        }
      }
    }
  }
}

pub mod aranea_queen {
  use std::{fmt::Debug, rc::Rc};

  use rapier2d::na::Vector2;

  use super::FramesLeft;

  #[derive(Clone)]
  pub enum LaunchSubstate {
    Starting(Vector2<f32>, FramesLeft),
    Cruising(FramesLeft),
    Stopping(FramesLeft),
  }

  impl Debug for LaunchSubstate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
      match self {
        Self::Starting(target, FramesLeft(frames_left)) => {
          write!(f, "Starting({}, {})", *target, frames_left)
        }
        Self::Cruising(FramesLeft(frames_left)) => write!(f, "Cruising({})", frames_left),
        Self::Stopping(FramesLeft(frames_left)) => write!(f, "Stopping({})", frames_left),
      }
    }
  }

  #[derive(Clone)]
  pub enum LaunchToEggSubstate {
    Launch(LaunchSubstate),
    Spraying(FramesLeft),
  }

  impl Debug for LaunchToEggSubstate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
      match self {
        Self::Launch(launch_substate) => write!(f, "Launch({:?})", launch_substate),
        Self::Spraying(FramesLeft(frames_left)) => write!(f, "Spraying({})", frames_left),
      }
    }
  }

  #[derive(Clone)]
  pub enum Phase1Substate {
    Root,
    LaunchToPlayer(LaunchSubstate),
    LaunchToEgg(LaunchToEggSubstate),
  }

  impl Debug for Phase1Substate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
      match self {
        Self::Root => write!(f, "Root"),
        Self::LaunchToPlayer(launch_substate) => write!(f, "LaunchToPlayer({:?})", launch_substate),
        Self::LaunchToEgg(launch_to_egg_substate) => {
          write!(f, "LaunchToEgg({:?})", launch_to_egg_substate)
        }
      }
    }
  }

  #[derive(Clone)]
  pub struct BouncesLeft(pub i32);

  #[derive(Clone)]
  pub enum Phase2Substate {
    Root,
    LaunchToPlayer(LaunchSubstate),
    LaunchToEgg(LaunchToEggSubstate),
    BounceOffWalls(BouncesLeft, LaunchSubstate),
  }

  impl Debug for Phase2Substate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
      match self {
        Self::Root => write!(f, "Root"),
        Self::LaunchToPlayer(launch_substate) => write!(f, "LaunchToPlayer({:?})", launch_substate),
        Self::LaunchToEgg(launch_to_egg_substate) => {
          write!(f, "LaunchToEgg({:?})", launch_to_egg_substate)
        }
        Self::BounceOffWalls(BouncesLeft(bounces_left), launch_substate) => {
          write!(f, "BounceOffWalls({}, {:?})", bounces_left, launch_substate)
        }
      }
    }
  }

  #[derive(Clone)]
  pub enum State {
    Idle,
    FirstLaunch(LaunchToEggSubstate),
    Phase1(Phase1Substate),
    Phase2(Phase2Substate),
    Cooldown(Rc<State>, FramesLeft),
  }

  impl Debug for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
      match self {
        Self::Idle => write!(f, "Idle"),
        Self::FirstLaunch(launch_to_egg_substate) => {
          write!(f, "FirstLaunch({:?})", launch_to_egg_substate)
        }
        Self::Phase1(phase_1_substate) => write!(f, "Phase1({:?})", phase_1_substate),
        Self::Phase2(phase_2_substate) => write!(f, "Phase2({:?})", phase_2_substate),
        Self::Cooldown(next_state, FramesLeft(frames_left)) => {
          write!(f, "Cooldown({:?}, {})", next_state, frames_left)
        }
      }
    }
  }
}

#[derive(Clone)]
pub struct EnemyAraneaQueen {
  pub state: aranea_queen::State,
  egg_handle: ColliderHandle,
}

impl EnemyAraneaQueen {
  pub fn new(egg_handle: ColliderHandle) -> Self {
    Self {
      state: aranea_queen::State::Idle,
      egg_handle,
    }
  }

  pub fn behavior(
    &self,
    handle: RigidBodyHandle,
    damageable: &Damageable,
    player_translation: &Vector2<f32>,
    collider_set: &ColliderSet,
    rigid_body_set: &RigidBodySet,
    narrow_phase: &NarrowPhase,
    rng: &RandGenerator,
    query_pipeline: &QueryPipeline,
  ) -> EnemyDecision {
    println!("{} {:?}", damageable.health, self.state);

    let self_rigid_body = &rigid_body_set[handle];
    let movement_force = stop_linvel(BALANCING.enemies.aranea.hold_force, self_rigid_body);
    match self.state.clone() {
      aranea_queen::State::Idle => {
        if narrow_phase
          .intersection_pairs_with(self.egg_handle)
          .any(|(_, _, colliding)| colliding)
          || damageable.health < damageable.max_health
        {
          let egg_translation = collider_set[self.egg_handle].translation();
          EnemyDecision {
            movement_force,
            ..EnemyDecision::default(
              handle,
              Enemy::AraneaQueen(Self {
                egg_handle: self.egg_handle,
                state: aranea_queen::State::FirstLaunch(aranea_queen::LaunchToEggSubstate::Launch(
                  aranea_queen::LaunchSubstate::Starting(*egg_translation, FramesLeft(BALANCING.enemies.aranea_queen.launch_starting_frames)),
                )),
              }),
            )
          }
        } else {
          EnemyDecision {
            movement_force,
            ..EnemyDecision::default(
              handle,
              Enemy::AraneaQueen(Self {
                egg_handle: self.egg_handle,
                state: aranea_queen::State::Idle,
              }),
            )
          }
        }
      }
      aranea_queen::State::FirstLaunch(launch_to_egg_state) => self.launch_to_egg_behavior(
        handle,
        self_rigid_body,
        launch_to_egg_state,
        aranea_queen::State::FirstLaunch,
        FramesLeft(BALANCING.enemies.aranea_queen.first_launch_spraying_frames),
        aranea_queen::State::Cooldown(
          Rc::new(aranea_queen::State::Phase1(
            aranea_queen::Phase1Substate::Root,
          )),
          FramesLeft(BALANCING.enemies.aranea_queen.first_launch_cooldown_frames),
        ),
      ),
      aranea_queen::State::Phase1(phase_1_substate) => match phase_1_substate {
        aranea_queen::Phase1Substate::Root => {
          if damageable.health / damageable.max_health < 0.5 {
            EnemyDecision {
              ..EnemyDecision::default(
                handle,
                Enemy::AraneaQueen(Self {
                  egg_handle: self.egg_handle,
                  state: aranea_queen::State::Phase2(aranea_queen::Phase2Substate::Root),
                }),
              )
            }
          } else if rng.gen_range(0.0, 1.0)
            < BALANCING.enemies.aranea_queen.phase_1_chance_of_egg_launch
          {
            let egg_translation = collider_set[self.egg_handle].translation();
            EnemyDecision {
              movement_force,
              ..EnemyDecision::default(
                handle,
                Enemy::AraneaQueen(Self {
                  egg_handle: self.egg_handle,
                  state: aranea_queen::State::Phase1(aranea_queen::Phase1Substate::LaunchToEgg(
                    aranea_queen::LaunchToEggSubstate::Launch(aranea_queen::LaunchSubstate::Starting(
                      *egg_translation,
                      FramesLeft(BALANCING.enemies.aranea_queen.launch_starting_frames)
                    )),
                  )),
                }),
              )
            }
          } else {
            EnemyDecision {
              movement_force,
              ..EnemyDecision::default(
                handle,
                Enemy::AraneaQueen(Self {
                  egg_handle: self.egg_handle,
                  state: aranea_queen::State::Phase1(aranea_queen::Phase1Substate::LaunchToPlayer(
                    aranea_queen::LaunchSubstate::Starting(*player_translation, FramesLeft(BALANCING.enemies.aranea_queen.launch_starting_frames)),
                  )),
                }),
              )
            }
          }
        }
        aranea_queen::Phase1Substate::LaunchToEgg(launch_to_egg_state) => self
          .launch_to_egg_behavior(
            handle,
            self_rigid_body,
            launch_to_egg_state,
            |next_state| {
              aranea_queen::State::Phase1(aranea_queen::Phase1Substate::LaunchToEgg(
                next_state,
              ))
            },
            FramesLeft(BALANCING.enemies.aranea_queen.phase_1_spraying_frames),
            aranea_queen::State::Cooldown(
              Rc::new(aranea_queen::State::Phase1(
                aranea_queen::Phase1Substate::Root,
              )),
              FramesLeft(
                BALANCING
                  .enemies
                  .aranea_queen
                  .phase_1_launch_to_egg_cooldown_frames,
              ),
            ),
          ),
        aranea_queen::Phase1Substate::LaunchToPlayer(launch_state) => self.launch_behavior(
          handle,
          self_rigid_body,
          launch_state,
          |next_launch_state| {
            aranea_queen::State::Phase1(aranea_queen::Phase1Substate::LaunchToPlayer(
              next_launch_state,
            ))
          },
          aranea_queen::State::Cooldown(
            Rc::new(aranea_queen::State::Phase1(
              aranea_queen::Phase1Substate::Root,
            )),
            FramesLeft(
              BALANCING
                .enemies
                .aranea_queen
                .phase_1_launch_to_player_cooldown_frames,
            ),
          ),
        ),
      },
      aranea_queen::State::Phase2(phase_2_state) => match phase_2_state {
        aranea_queen::Phase2Substate::Root => {
          if rng.gen_range(0.0, 1.0)
            < BALANCING.enemies.aranea_queen.phase_2_chance_of_egg_launch
          {
            let egg_translation = collider_set[self.egg_handle].translation();
            EnemyDecision {
              movement_force,
              ..EnemyDecision::default(
                handle,
                Enemy::AraneaQueen(Self {
                  egg_handle: self.egg_handle,
                  state: aranea_queen::State::Phase2(aranea_queen::Phase2Substate::LaunchToEgg(
                    aranea_queen::LaunchToEggSubstate::Launch(aranea_queen::LaunchSubstate::Starting(
                      *egg_translation, FramesLeft(BALANCING.enemies.aranea_queen.launch_starting_frames)
                    )),
                  )),
                }),
              )
            }
          } else {
            let angle_to_player = (player_translation - self_rigid_body.translation()).angle(&vector![1.0, 0.0]);
            let random_angle = rng.gen_range(angle_to_player + (0.5 * PI), angle_to_player + (1.5 * PI));
            let dir_vec = distance_projection_physics(random_angle, 1.0).into_vec().normalize();
            let (_, distance) = query_pipeline.cast_ray(&Ray::new((*self_rigid_body.translation()).into(), dir_vec), 200.0, true).expect("Hit max query distance when attempting to bounce aranea queen; did you accidentally allow it to access an unconstrained space?");
            let target_translation = self_rigid_body.translation() + (dir_vec * distance);
            let num_bounces = aranea_queen::BouncesLeft(rng.gen_range(1, BALANCING.enemies.aranea_queen.phase_2_max_num_bounces));
            EnemyDecision {
              movement_force,
              ..EnemyDecision::default(
                handle,
                Enemy::AraneaQueen(Self {
                  egg_handle: self.egg_handle,
                  state: aranea_queen::State::Phase2(aranea_queen::Phase2Substate::BounceOffWalls(
                    num_bounces,
                    aranea_queen::LaunchSubstate::Starting(target_translation, FramesLeft(0)),
                  )),
                }),
              )
            }
          }
        }
        aranea_queen::Phase2Substate::LaunchToEgg(launch_to_egg_state) => self
          .launch_to_egg_behavior(
            handle,
            self_rigid_body,
            launch_to_egg_state,
            |next_state| {
              aranea_queen::State::Phase2(aranea_queen::Phase2Substate::LaunchToEgg(next_state))
            },
            FramesLeft(BALANCING.enemies.aranea_queen.phase_2_spraying_frames),
            aranea_queen::State::Cooldown(
              Rc::new(aranea_queen::State::Phase2(
                aranea_queen::Phase2Substate::Root,
              )),
              FramesLeft(
                BALANCING
                  .enemies
                  .aranea_queen
                  .phase_2_launch_to_egg_cooldown_frames,
              ),
            ),
          ),
        aranea_queen::Phase2Substate::LaunchToPlayer(launch_state) => self.launch_behavior(
          handle,
          self_rigid_body,
          launch_state,
          |next_state| {
            aranea_queen::State::Phase2(aranea_queen::Phase2Substate::LaunchToPlayer(next_state))
          },
          aranea_queen::State::Cooldown(
            Rc::new(aranea_queen::State::Phase2(
              aranea_queen::Phase2Substate::Root,
            )),
            FramesLeft(
              BALANCING
                .enemies
                .aranea_queen
                .phase_2_launch_to_player_cooldown_frames,
            ),
          ),
        ),
        aranea_queen::Phase2Substate::BounceOffWalls(
          aranea_queen::BouncesLeft(bounces_left),
          launch_state,
        ) => self.launch_behavior(
          handle,
          self_rigid_body,
          launch_state,
          |next_state| {
            aranea_queen::State::Phase2(aranea_queen::Phase2Substate::BounceOffWalls(aranea_queen::BouncesLeft(bounces_left), next_state))
          },
          if bounces_left > 0 {
            let random_angle = rng.gen_range(0.0, 2.0 * PI);
            let dir_vec = distance_projection_physics(random_angle, 1.0).into_vec().normalize();
            let (_, distance) = query_pipeline.cast_ray(&Ray::new((*self_rigid_body.translation()).into(), dir_vec), 200.0, true).expect("Hit max query distance when attempting to bounce aranea queen; did you accidentally allow it to access an unconstrained space?");
            let target_translation = self_rigid_body.translation() + (dir_vec * distance);
            aranea_queen::State::Cooldown(
              Rc::new(aranea_queen::State::Phase2(
                aranea_queen::Phase2Substate::BounceOffWalls(
                  aranea_queen::BouncesLeft(bounces_left - 1),
                  aranea_queen::LaunchSubstate::Starting(target_translation, FramesLeft(BALANCING.enemies.aranea_queen.launch_starting_frames)),
                ),
              )),
              FramesLeft(
                BALANCING
                  .enemies
                  .aranea_queen
                  .phase_2_bounce_cooldown_frames,
              ),
            )
          } else {
            aranea_queen::State::Cooldown(
              Rc::new(aranea_queen::State::Phase2(
                aranea_queen::Phase2Substate::LaunchToPlayer(aranea_queen::LaunchSubstate::Starting(*player_translation, FramesLeft(BALANCING.enemies.aranea_queen.launch_starting_frames))),
              )),
              FramesLeft(
                BALANCING
                  .enemies
                  .aranea_queen
                  .phase_2_bounce_cooldown_frames,
              ),
            )
          },
        ),
      },
      aranea_queen::State::Cooldown(next_state, FramesLeft(frames_left)) => {
        if frames_left > 0 {
          EnemyDecision {
            movement_force: stop_linvel(BALANCING.enemies.aranea_queen.launch_force, self_rigid_body),
            ..EnemyDecision::default(
              handle,
              Enemy::AraneaQueen(Self {
                egg_handle: self.egg_handle,
                state: aranea_queen::State::Cooldown(
                  Rc::clone(&next_state),
                  FramesLeft(frames_left - 1),
                ),
              }),
            )
          }
        } else {
          EnemyDecision {
            ..EnemyDecision::default(
              handle,
              Enemy::AraneaQueen(Self {
                egg_handle: self.egg_handle,
                state: next_state.as_ref().clone(),
              }),
            )
          }
        }
      }
    }
  }

  fn launch_to_egg_behavior(
    &self,
    handle: RigidBodyHandle,
    self_rigid_body: &RigidBody,
    launch_to_egg_state: aranea_queen::LaunchToEggSubstate,
    outer_state: impl Fn(aranea_queen::LaunchToEggSubstate) -> aranea_queen::State,
    spraying_frames: FramesLeft,
    next_state: aranea_queen::State,
  ) -> EnemyDecision {
    match launch_to_egg_state {
      aranea_queen::LaunchToEggSubstate::Launch(launch_state) => self.launch_behavior(
        handle,
        self_rigid_body,
        launch_state,
        |launch_state| outer_state(aranea_queen::LaunchToEggSubstate::Launch(launch_state)),
        outer_state(aranea_queen::LaunchToEggSubstate::Spraying(spraying_frames)),
      ),
      aranea_queen::LaunchToEggSubstate::Spraying(FramesLeft(frames_left)) => {
        if frames_left > 0 {
          let weapon_outputs = if frames_left % BALANCING.enemies.aranea_queen.spray_interval == 0 {
            let base_angle = BALANCING.enemies.aranea_queen.spraying_speed * frames_left as f32;
            let angles = (0..BALANCING.enemies.aranea_queen.num_spraying).map(|count| {
              base_angle
                + (count as f32 * 2.0 * PI / BALANCING.enemies.aranea_queen.num_spraying as f32)
            });
            angles
              .map(|angle| WeaponOutput {
                damage: BALANCING.enemies.defender.damage,
                component_set: ComponentSet::new().insert(SimpleSprite {
                  kind: sprite::AraneaQueenProjectile,
                }),
                ..WeaponOutput::default(WeaponOutputKind::Projectile(Projectile {
                  initial_impulse: distance_projection_physics(angle, 0.7),
                  ..Projectile::default(
                    ColliderBuilder::ball(0.2)
                      .collision_groups(ENEMY_PROJECTILE_INTERACTION_GROUPS)
                      .build(),
                  )
                }))
              })
              .collect::<Vec<_>>()
          } else {
            vec![]
          };
          EnemyDecision {
            weapon_outputs,
            movement_force: stop_linvel(
              BALANCING.enemies.aranea_queen.launch_force,
              self_rigid_body,
            ),
            ..EnemyDecision::default(
              handle,
              Enemy::AraneaQueen(Self {
                egg_handle: self.egg_handle,
                state: outer_state(aranea_queen::LaunchToEggSubstate::Spraying(FramesLeft(
                  frames_left - 1,
                ))),
              }),
            )
          }
        } else {
          EnemyDecision {
            ..EnemyDecision::default(
              handle,
              Enemy::AraneaQueen(Self {
                egg_handle: self.egg_handle,
                state: next_state,
              }),
            )
          }
        }
      }
    }
  }

  fn launch_behavior(
    &self,
    handle: RigidBodyHandle,
    self_rigid_body: &RigidBody,
    launch_state: aranea_queen::LaunchSubstate,
    outer_state: impl Fn(aranea_queen::LaunchSubstate) -> aranea_queen::State,
    next_state: aranea_queen::State,
  ) -> EnemyDecision {
    match launch_state {
      aranea_queen::LaunchSubstate::Starting(target_translation, FramesLeft(frames_left)) => {
        if frames_left > 0 {
          EnemyDecision {
            ..EnemyDecision::default(
              handle,
              Enemy::AraneaQueen(Self {
                egg_handle: self.egg_handle,
                state: outer_state(aranea_queen::LaunchSubstate::Starting(
                  target_translation,
                  FramesLeft(frames_left - 1),
                )),
              }),
            )
          }
        } else {
          let self_translation = self_rigid_body.translation();

          let vector_to_target = target_translation - self_translation;

          let movement_force =
            vector_to_target.normalize() * BALANCING.enemies.aranea_queen.launch_force;

          let launch_frames = (vector_to_target.magnitude()
            / (movement_force.magnitude() / self_rigid_body.mass())
            * 60.0) as i32;

          EnemyDecision {
            movement_force,
            ..EnemyDecision::default(
              handle,
              Enemy::AraneaQueen(Self {
                egg_handle: self.egg_handle,
                state: outer_state(aranea_queen::LaunchSubstate::Cruising(FramesLeft(
                  launch_frames,
                ))),
              }),
            )
          }
        }
      }
      aranea_queen::LaunchSubstate::Cruising(FramesLeft(frames_left)) => {
        if frames_left > 0 {
          EnemyDecision {
            ..EnemyDecision::default(
              handle,
              Enemy::AraneaQueen(Self {
                egg_handle: self.egg_handle,
                state: outer_state(aranea_queen::LaunchSubstate::Cruising(FramesLeft(
                  frames_left - 1,
                ))),
              }),
            )
          }
        } else {
          EnemyDecision {
            ..EnemyDecision::default(
              handle,
              Enemy::AraneaQueen(Self {
                egg_handle: self.egg_handle,
                state: outer_state(aranea_queen::LaunchSubstate::Stopping(FramesLeft(
                  BALANCING.enemies.aranea_queen.stopping_frames,
                ))),
              }),
            )
          }
        }
      }
      aranea_queen::LaunchSubstate::Stopping(FramesLeft(frames_left)) => {
        if frames_left > 0 {
          EnemyDecision {
            movement_force: self_rigid_body.linvel().normalize()
              * -1.0
              * BALANCING.enemies.aranea_queen.stopping_force(),
            ..EnemyDecision::default(
              handle,
              Enemy::AraneaQueen(Self {
                egg_handle: self.egg_handle,
                state: outer_state(aranea_queen::LaunchSubstate::Stopping(FramesLeft(
                  frames_left - 1,
                ))),
              }),
            )
          }
        } else {
          EnemyDecision {
            movement_force: self_rigid_body.linvel()
              * -1.0
              * BALANCING.enemies.aranea.stopping_force(),
            ..EnemyDecision::default(
              handle,
              Enemy::AraneaQueen(Self {
                egg_handle: self.egg_handle,
                state: next_state,
              }),
            )
          }
        }
      }
    }
  }
}

pub mod dangler {
  use std::f32::consts::PI;

  use rapier2d::{dynamics::RigidBodyHandle, prelude::*};

  use crate::{
    balance::BALANCING,
    combat::{Projectile, WeaponOutput, WeaponOutputKind, distance_projection_physics},
    ecs::{ComponentSet, DanglerIndexedChainMount, Enemy, ExplodeOnCollision, SimpleSprite},
    enemy::{detect_player_los, rotate_angle_to_target},
    load_map::ENEMY_PROJECTILE_INTERACTION_GROUPS,
    physics::{PhysicsSystem, absolute_angle},
    sprite::SimpleSpriteTextureKind,
  };

  use super::{EnemyDecision, FramesLeft};

  #[derive(Clone)]
  pub enum Direction {
    Ascend,
    Descend,
  }

  #[derive(Clone)]
  pub enum State {
    AttachNext(FramesLeft),
    DetachPrev(FramesLeft, RigidBodyHandle),
  }

  #[derive(Clone)]
  pub enum GunState {
    Idle,
    Cooldown(FramesLeft),
    Shooting,
  }

  #[derive(Clone)]
  pub struct EnemyDangler {
    pub state: State,
    pub cur_mount_rigid_body: RigidBodyHandle,
    pub cur_mount_index: i32,
    pub max_mount_index: i32,
    pub direction: Direction,
    pub gun_angle: f32,
    pub gun_state: GunState,
    pub gun_burst_count: i32,
  }

  /***
  Dangler, changed from crawler
  Dangler uses the chain just like the player ability. Mount points are annotated with a tiled param that is an index, and the dangler walks along the mount points by that index, ascending or descending by Direction, turning around at either end. Waits until in range of next mount point and grabs it before letting go of the previous one, once at the last mount point hangs on end mount point for a bit before heading back. Shoots at player from turret.
  **/
  impl EnemyDangler {
    pub fn new(
      direction: Direction,
      max_mount_index: i32,
      initial_mount_rigid_body: RigidBodyHandle,
    ) -> Self {
      Self {
        state: State::AttachNext(FramesLeft(
          BALANCING.enemies.dangler.attach_next_initial_frames,
        )),
        cur_mount_rigid_body: initial_mount_rigid_body,
        cur_mount_index: 0,
        max_mount_index,
        direction,
        gun_angle: 0.0,
        gun_state: GunState::Idle,
        gun_burst_count: 0,
      }
    }

    fn next_mount(&self) -> (i32, Direction) {
      match self.direction {
        Direction::Ascend => {
          if self.cur_mount_index == self.max_mount_index {
            (self.cur_mount_index - 1, Direction::Descend)
          } else {
            (self.cur_mount_index + 1, Direction::Ascend)
          }
        }
        Direction::Descend => {
          if self.cur_mount_index == 0 {
            (self.cur_mount_index + 1, Direction::Ascend)
          } else {
            (self.cur_mount_index - 1, Direction::Descend)
          }
        }
      }
    }

    pub fn behavior(
      &self,
      handle: RigidBodyHandle,
      physics_system: &PhysicsSystem,
      query_pipeline: &QueryPipeline,
    ) -> EnemyDecision {
      let balancing = &BALANCING.enemies.dangler;
      let rigid_body_set = &physics_system.rigid_body_set;
      let narrow_phase = &physics_system.narrow_phase;

      let self_rigid_body = &rigid_body_set[handle];
      let adjust_chains = vec![(self.cur_mount_rigid_body, 3.0, 0.06)];

      let player_los = detect_player_los(
        &physics_system.rigid_body_set,
        physics_system.player_handle,
        handle,
        query_pipeline,
        &physics_system.collider_set,
      );

      let gun_angle = if player_los {
        let player_translation =
          physics_system.rigid_body_set[physics_system.player_handle].translation();
        let vector_to_player = player_translation - self_rigid_body.translation();
        let target_angle = -absolute_angle(vector_to_player) + (3.0 * PI / 2.0);

        self.gun_angle
          + rotate_angle_to_target(
            self_rigid_body.rotation().angle() + self.gun_angle,
            target_angle,
            balancing.gun_angle_increment,
          )
      } else {
        self.gun_angle
      };

      let (gun_state, gun_burst_count) = match self.gun_state {
        GunState::Idle => (
          if player_los {
            GunState::Cooldown(FramesLeft(balancing.cooldown_initial_frames))
          } else {
            GunState::Idle
          },
          self.gun_burst_count,
        ),
        GunState::Cooldown(FramesLeft(0)) => (GunState::Shooting, self.gun_burst_count),
        GunState::Cooldown(FramesLeft(frames_left)) => (
          GunState::Cooldown(FramesLeft(frames_left - 1)),
          self.gun_burst_count,
        ),
        GunState::Shooting => {
          if self.gun_burst_count + 1 >= balancing.shots_per_burst {
            (
              GunState::Cooldown(FramesLeft(balancing.cooldown_initial_frames)),
              0,
            )
          } else {
            (
              GunState::Cooldown(FramesLeft(balancing.burst_cooldown_initial_frames)),
              self.gun_burst_count + 1,
            )
          }
        }
      };

      let new_weapon_outputs = if let GunState::Shooting = gun_state {
        let initial_impulse = distance_projection_physics(
          self_rigid_body.rotation().angle() + gun_angle + PI / 2.0,
          balancing.projectile_initial_force,
        );

        vec![WeaponOutput {
          component_set: ComponentSet::new()
            .insert(SimpleSprite {
              kind: SimpleSpriteTextureKind::MissileProjectile,
            })
            .insert(ExplodeOnCollision {
              radius: 1.5,
              strength: BALANCING.player.missile_explosion_strength,
              damage: 10.0,
              interaction_groups: ENEMY_PROJECTILE_INTERACTION_GROUPS,
            }),
          ..WeaponOutput::default(WeaponOutputKind::Projectile(Projectile {
            initial_impulse,
            force_mod: 2.0,
            collider: ColliderBuilder::ball(0.25)
              .collision_groups(ENEMY_PROJECTILE_INTERACTION_GROUPS)
              .build(),
          }))
        }]
      } else {
        vec![]
      };

      match self.state {
        State::AttachNext(FramesLeft(0)) => {
          let next_mount = self_rigid_body
            .colliders()
            .iter()
            .flat_map(|collider_handle| {
              narrow_phase
                .intersection_pairs_with(*collider_handle)
                .filter(|(_, _, contact)| *contact)
                .map(|(collider1, collider2, _)| {
                  if collider1 == *collider_handle {
                    collider2
                  } else {
                    collider1
                  }
                })
            })
            .filter_map(|other_handle| physics_system.query_collider(other_handle))
            .filter_map(|entity| entity.components.get::<DanglerIndexedChainMount>())
            .find(|mount_point| mount_point.index == self.next_mount().0);

          if let Some(next_mount) = next_mount {
            EnemyDecision {
              attach_chain_mount_points: vec![next_mount.chain_mount_area.target_mount_body],
              weapon_outputs: new_weapon_outputs,
              ..EnemyDecision::default(
                handle,
                Enemy::Dangler(Self {
                  state: State::DetachPrev(
                    FramesLeft(balancing.detach_prev_initial_frames),
                    self.cur_mount_rigid_body,
                  ),
                  cur_mount_index: self.next_mount().0,
                  direction: self.next_mount().1,
                  cur_mount_rigid_body: next_mount.chain_mount_area.target_mount_body,
                  gun_angle,
                  gun_burst_count,
                  gun_state,
                  ..self.clone()
                }),
              )
            }
          } else {
            EnemyDecision {
              weapon_outputs: new_weapon_outputs,
              adjust_chains,
              ..EnemyDecision::default(
                handle,
                Enemy::Dangler(Self {
                  gun_angle,
                  gun_burst_count,
                  gun_state,
                  ..self.clone()
                }),
              )
            }
          }
        }
        State::AttachNext(FramesLeft(frames_left)) => EnemyDecision {
          weapon_outputs: new_weapon_outputs,
          adjust_chains,
          ..EnemyDecision::default(
            handle,
            Enemy::Dangler(Self {
              state: State::AttachNext(FramesLeft(frames_left - 1)),
              gun_angle,
              gun_burst_count,
              gun_state,
              ..self.clone()
            }),
          )
        },
        State::DetachPrev(FramesLeft(0), prev_rigid_body) => EnemyDecision {
          weapon_outputs: new_weapon_outputs,
          detach_chain_mount_points: vec![prev_rigid_body],
          ..EnemyDecision::default(
            handle,
            Enemy::Dangler(Self {
              state: State::AttachNext(FramesLeft(balancing.attach_next_initial_frames)),
              gun_angle,
              gun_burst_count,
              gun_state,
              ..self.clone()
            }),
          )
        },
        State::DetachPrev(FramesLeft(frames_left), prev_rigid_body) => EnemyDecision {
          weapon_outputs: new_weapon_outputs,
          adjust_chains,
          ..EnemyDecision::default(
            handle,
            Enemy::Dangler(Self {
              state: State::DetachPrev(FramesLeft(frames_left - 1), prev_rigid_body),
              gun_angle,
              gun_burst_count,
              gun_state,
              ..self.clone()
            }),
          )
        },
      }
    }
  }
}

#[derive(Clone)]
pub enum EnemyDefenderState {
  Idle,
  WakingUp(i32),
  Shooting(i32),
  Cooldown(i32, i32),
}

#[derive(Clone)]
pub struct EnemyDefender {
  pub state: EnemyDefenderState,
}

impl EnemyDefender {
  pub fn new() -> Self {
    Self {
      state: EnemyDefenderState::Idle,
    }
  }

  pub fn behavior(
    &self,
    handle: RigidBodyHandle,
    player_handle: RigidBodyHandle,
    player_translation: &Vector2<f32>,
    collider_set: &ColliderSet,
    rigid_body_set: &RigidBodySet,
    query_pipeline: &QueryPipeline,
  ) -> EnemyDecision {
    let self_rigid_body = &rigid_body_set[handle];

    let movement_force = stop_linvel(BALANCING.enemies.defender.hold_force, self_rigid_body);

    match self.state {
      EnemyDefenderState::Idle => {
        let self_translation = self_rigid_body.translation();

        let direction_to_player = player_translation - self_translation;

        if let Some((reached_handle, _)) = query_pipeline.cast_ray(
          &Ray::new((*self_translation).into(), direction_to_player),
          BALANCING.enemies.defender.aggro_range,
          true,
        ) && let Some(reached_parent_handle) = collider_set[reached_handle].parent()
          && reached_parent_handle == player_handle
        {
          EnemyDecision {
            movement_force,
            ..EnemyDecision::default(
              handle,
              Enemy::Defender(Self {
                state: EnemyDefenderState::WakingUp(BALANCING.enemies.defender.waking_up_frames),
              }),
            )
          }
        } else {
          EnemyDecision {
            movement_force,
            ..EnemyDecision::default(
              handle,
              Enemy::Defender(Self {
                state: EnemyDefenderState::Idle,
              }),
            )
          }
        }
      }
      EnemyDefenderState::WakingUp(frames_left) => {
        if frames_left > 0 {
          EnemyDecision {
            movement_force,
            ..EnemyDecision::default(
              handle,
              Enemy::Defender(Self {
                state: EnemyDefenderState::WakingUp(frames_left - 1),
              }),
            )
          }
        } else {
          EnemyDecision {
            movement_force,
            ..EnemyDecision::default(
              handle,
              Enemy::Defender(Self {
                state: EnemyDefenderState::Shooting(0),
              }),
            )
          }
        }
      }
      EnemyDefenderState::Shooting(count) => {
        let ease_ddt = easing::ease_in_out_sine_ddt() * 2.0 * PI;

        let x = count as f32 / BALANCING.enemies.defender.ease_period;

        let angvel = ease_ddt.at(x);
        let angle = self_rigid_body.rotation().angle();

        let weapon_output = |offset: f32| WeaponOutput {
          damage: BALANCING.enemies.defender.damage,
          component_set: ComponentSet::new().insert(SimpleSprite {
            kind: sprite::SniperProjectile,
          }),
          ..WeaponOutput::default(WeaponOutputKind::Projectile(Projectile {
            initial_impulse: distance_projection_physics(
              offset + angle,
              BALANCING.enemies.defender.shoot_force,
            ),
            ..Projectile::default(
              ColliderBuilder::ball(0.1)
                .collision_groups(ENEMY_PROJECTILE_INTERACTION_GROUPS)
                .build(),
            )
          }))
        };

        let weapon_outputs = (0..8)
          .map(|offset| weapon_output(offset as f32 * PI / 4.0))
          .collect_vec();

        EnemyDecision {
          angvel: Some(angvel),
          movement_force,
          weapon_outputs,
          ..EnemyDecision::default(
            handle,
            Enemy::Defender(EnemyDefender {
              state: EnemyDefenderState::Cooldown(
                count,
                BALANCING.enemies.defender.cooldown_initial_frames,
              ),
            }),
          )
        }
      }
      EnemyDefenderState::Cooldown(count, frames_left) => {
        let ease = easing::ease_in_out_sine_ddt() * 2.0 * PI;

        let x = count as f32 / BALANCING.enemies.defender.ease_period;

        let angvel = ease.at(x);

        if frames_left > 0 {
          EnemyDecision {
            angvel: Some(angvel),
            movement_force,
            ..EnemyDecision::default(
              handle,
              Enemy::Defender(EnemyDefender {
                state: EnemyDefenderState::Cooldown(count, frames_left - 1),
              }),
            )
          }
        } else {
          EnemyDecision {
            angvel: Some(angvel),
            movement_force,
            ..EnemyDecision::default(
              handle,
              Enemy::Defender(EnemyDefender {
                state: EnemyDefenderState::Shooting(
                  (count + 1) % BALANCING.enemies.defender.ease_period as i32,
                ),
              }),
            )
          }
        }
      }
    }
  }
}

pub mod defender_prime {
  use std::collections::HashSet;

  use super::*;

  #[derive(Clone)]
  pub enum State {
    Idle,
    Active(TurretState, SeekerSpawnState),
  }
  use State::*;

  #[derive(Clone)]
  pub enum TurretState {
    Shooting(i32),
    Cooldown(i32, FramesLeft),
  }
  use TurretState::*;

  #[derive(Clone)]
  pub enum SeekerSpawnState {
    Cooldown(FramesLeft),
    Ready(HashSet<SeekerSpawnPosition>, FramesLeft),
    Spawning(HashSet<SeekerSpawnPosition>),
  }
  use SeekerSpawnState::*;

  #[derive(Clone, Copy, Hash, PartialEq, Eq)]
  pub enum SeekerSpawnPosition {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
  }

  use SeekerSpawnPosition::*;

  const SEEKER_SPAWN_POSITION_CHOICES: [SeekerSpawnPosition; 4] =
    [TopLeft, TopRight, BottomLeft, BottomRight];

  pub fn child_spawn_locations(
    self_translation: Vector2<f32>,
    self_rotation: f32,
    seeker_position_choices: &HashSet<SeekerSpawnPosition>,
    distance: f32,
  ) -> Vec<(Vector2<f32>, f32)> {
    seeker_position_choices
      .iter()
      .map(|choice| match choice {
        TopLeft => (3.0 * PI) / 4.0,
        TopRight => -(3.0 * PI) / 4.0,
        BottomLeft => PI / 4.0,
        BottomRight => -PI / 4.0,
      })
      .map(|rotation| {
        let rotation = rotation - self_rotation;
        (
          self_translation + distance_projection_physics(rotation, distance).into_vec(),
          -rotation,
        )
      })
      .collect_vec()
  }

  #[derive(Clone)]
  pub struct EnemyDefenderPrime {
    pub state: State,
    pub turret_angle: f32,
  }

  impl EnemyDefenderPrime {
    pub fn behavior(
      &self,
      handle: RigidBodyHandle,
      rng: &RandGenerator,
      rigid_body_set: &RigidBodySet,
      player_handle: RigidBodyHandle,
      query_pipeline: &QueryPipeline,
      collider_set: &ColliderSet,
    ) -> EnemyDecision {
      let balancing = &BALANCING.enemies.defender_prime;
      let movement_force = stop_linvel(100.0, &rigid_body_set[handle]);
      let player_translation = *rigid_body_set[player_handle].translation();

      match &self.state {
        Idle => {
          if detect_player_los(
            rigid_body_set,
            player_handle,
            handle,
            query_pipeline,
            collider_set,
          ) {
            EnemyDecision {
              movement_force,
              ..EnemyDecision::default(
                handle,
                Enemy::DefenderPrime(Self {
                  state: Active(
                    TurretState::Shooting(0),
                    SeekerSpawnState::Cooldown(FramesLeft(balancing.seeker_spawn_cooldown_frames)),
                  ),
                  turret_angle: self.turret_angle,
                }),
              )
            }
          } else {
            EnemyDecision {
              movement_force,
              ..EnemyDecision::default(
                handle,
                Enemy::DefenderPrime(Self {
                  state: Idle,
                  turret_angle: self.turret_angle,
                }),
              )
            }
          }
        }
        Active(turret_state, seeker_spawn_state) => {
          let (turret_state, new_projectiles) = match turret_state {
            TurretState::Cooldown(shots_left, FramesLeft(frames_left)) => {
              if *frames_left > 0 {
                (
                  TurretState::Cooldown(*shots_left, FramesLeft(*frames_left - 1)),
                  vec![],
                )
              } else {
                (Shooting(*shots_left), vec![])
              }
            }
            Shooting(shots_left) => (
              if *shots_left > 0 {
                TurretState::Cooldown(
                  *shots_left - 1,
                  FramesLeft(balancing.mid_burst_cooldown_frames),
                )
              } else {
                TurretState::Cooldown(
                  balancing.burst_num_shots,
                  FramesLeft(balancing.between_burst_cooldown_frames),
                )
              },
              vec![WeaponOutput {
                damage: balancing.projectile_damage,
                component_set: ComponentSet::new().insert(SimpleSprite {
                  kind: sprite::SniperProjectile,
                }),
                ..WeaponOutput::default(WeaponOutputKind::Projectile(Projectile {
                  collider: ColliderBuilder::ball(balancing.projectile_radius)
                    .collision_groups(ENEMY_PROJECTILE_INTERACTION_GROUPS)
                    .build(),
                  initial_impulse: distance_projection_physics(self.turret_angle, 1.0),
                  force_mod: balancing.shoot_force,
                }))
              }],
            ),
          };

          let (seeker_spawn_state, new_seekers) = match seeker_spawn_state {
            SeekerSpawnState::Cooldown(FramesLeft(frames_left)) => {
              if *frames_left > 0 {
                (
                  SeekerSpawnState::Cooldown(FramesLeft(frames_left - 1)),
                  vec![],
                )
              } else {
                let num_seekers = rng.gen_range(2, 4);

                let mut position_set = SEEKER_SPAWN_POSITION_CHOICES.to_vec();
                let seeker_position_choices = (0..num_seekers)
                  .map(|_| {
                    let chosen_index = rng.gen_range(0, position_set.len());
                    let chosen_position = position_set[chosen_index];
                    position_set.remove(chosen_index);
                    chosen_position
                  })
                  .collect::<HashSet<_>>();

                (
                  SeekerSpawnState::Ready(
                    seeker_position_choices,
                    FramesLeft(balancing.seeker_spawn_ready_frames),
                  ),
                  vec![],
                )
              }
            }
            Ready(seeker_position_choices, FramesLeft(frames_left)) => {
              if *frames_left > 0 {
                (
                  Ready(seeker_position_choices.clone(), FramesLeft(frames_left - 1)),
                  vec![],
                )
              } else {
                (Spawning(seeker_position_choices.clone()), vec![])
              }
            }
            Spawning(seeker_position_choices) => {
              let self_rigid_body = &rigid_body_set[handle];
              let self_translation = *self_rigid_body.translation();
              let self_rotation = self_rigid_body.rotation().angle();
              let children = child_spawn_locations(
                self_translation,
                self_rotation,
                seeker_position_choices,
                balancing.seeker_spawn_position_offset,
              )
              .into_iter()
              .map(|(position, rotation)| EnemyDecisionEnemySpawn {
                enemy_spawn: EnemySpawn::new(EnemySpawnEnemy::Seeker, position, rotation, None),
                initial_force: (position - self_translation)
                  / balancing.seeker_spawn_position_offset
                  * 10.0,
              })
              .collect_vec();

              (
                SeekerSpawnState::Cooldown(FramesLeft(balancing.seeker_spawn_cooldown_frames)),
                children,
              )
            }
          };

          let turret_angle = {
            let vector_to_player = player_translation - rigid_body_set[handle].translation();
            absolute_angle(vector![vector_to_player.x, -vector_to_player.y])
          };

          EnemyDecision {
            weapon_outputs: new_projectiles,
            enemies_to_spawn: new_seekers,
            movement_force,
            ..EnemyDecision::default(
              handle,
              Enemy::DefenderPrime(Self {
                state: Active(turret_state, seeker_spawn_state),
                turret_angle,
              }),
            )
          }
        }
      }
    }

    pub fn new() -> Self {
      Self {
        state: Idle,
        turret_angle: 0.0,
      }
    }
  }
}
pub use defender_prime::EnemyDefenderPrime;

#[derive(Clone)]
pub struct EnemySeeker;

impl EnemySeeker {
  pub fn behavior(
    &self,
    handle: RigidBodyHandle,
    player_translation: &Vector2<f32>,
    physics_rigid_bodies: &RigidBodySet,
  ) -> EnemyDecision {
    let self_rigid_body = &physics_rigid_bodies[handle];
    let angvel = rotate_angvel_to_target(
      10.0,
      self_rigid_body,
      absolute_angle(*self_rigid_body.linvel()),
    );
    let movement_force = {
      let direction_to_player = player_translation - self_rigid_body.translation();
      let velocity_towards_player = (self_rigid_body.linvel().dot(&direction_to_player)
        / direction_to_player.magnitude())
        * direction_to_player.normalize();

      let velocity_away_from_player = self_rigid_body.linvel() - velocity_towards_player;

      (if velocity_towards_player.magnitude() >= BALANCING.enemies.seeker.speed_cap {
        vec_zero()
      } else {
        direction_to_player.normalize() * BALANCING.enemies.seeker.speed
      }) - velocity_away_from_player.normalize() * BALANCING.enemies.seeker.speed * 0.3
    };
    EnemyDecision {
      movement_force,
      angvel: Some(angvel),
      ..EnemyDecision::default(handle, Enemy::Seeker(Self))
    }
  }
}

#[derive(Clone)]
pub struct EnemySeekerGenerator {
  pub cooldown: i32,
}

impl EnemySeekerGenerator {
  pub fn behavior(
    &self,
    handle: RigidBodyHandle,
    player_translation: &Vector2<f32>,
    physics_rigid_bodies: &RigidBodySet,
  ) -> EnemyDecision {
    let should_spawn_enemy = self.cooldown % BALANCING.enemies.seeker_generator.spawn_cooldown == 0;
    EnemyDecision {
      enemies_to_spawn: if should_spawn_enemy {
        let self_rigid_body = &physics_rigid_bodies[handle];
        let direction_to_player = player_translation - self_rigid_body.translation();
        let initial_force =
          direction_to_player.normalize() * BALANCING.enemies.seeker_generator.initial_force;
        vec![EnemyDecisionEnemySpawn {
          initial_force,
          enemy_spawn: EnemySpawn::new(
            EnemySpawnEnemy::Seeker,
            *self_rigid_body.translation(),
            0.0,
            None,
          ),
        }]
      } else {
        vec![]
      },
      ..EnemyDecision::default(
        handle,
        Enemy::SeekerGenerator(Self {
          cooldown: self.cooldown - 1,
        }),
      )
    }
  }
}

#[derive(Clone)]
pub enum EnemySniperState {
  Idle,
  Shooting,
  Cooldown(i32),
}

#[derive(Clone)]
pub struct EnemySniper {
  pub state: EnemySniperState,
}

impl EnemySniper {
  pub fn new() -> Self {
    Self {
      state: EnemySniperState::Idle,
    }
  }

  pub fn behavior(
    &self,
    handle: RigidBodyHandle,
    player_handle: RigidBodyHandle,
    collider_set: &ColliderSet,
    rigid_body_set: &RigidBodySet,
    query_pipeline: &QueryPipeline,
  ) -> EnemyDecision {
    let player_rigid_body = &rigid_body_set[player_handle];
    let player_translation = player_rigid_body.translation();
    let self_rigid_body = &rigid_body_set[handle];
    let self_translation = self_rigid_body.translation();
    let direction_to_player = player_translation - self_translation;
    let movement_force = stop_linvel(BALANCING.enemies.sniper.hold_force, self_rigid_body);
    let player_relative_velocity = *player_rigid_body.linvel() - *self_rigid_body.linvel();
    let lead_direction = calculate_lead_direction(
      direction_to_player,
      player_relative_velocity,
      BALANCING.enemies.sniper.shooting_force / BALANCING.enemies.sniper.collider_mass,
    )
    .unwrap_or(vector![1.0, 0.0]);
    let target_angle = PI + absolute_angle(lead_direction);
    let angvel = rotate_angvel_to_target(
      BALANCING.enemies.sniper.rotation_force,
      self_rigid_body,
      target_angle,
    );

    match self.state {
      EnemySniperState::Idle => {
        if let Some((reached_handle, _)) = query_pipeline.cast_ray(
          &Ray::new((*self_translation).into(), direction_to_player),
          BALANCING.enemies.sniper.aggro_range,
          true,
        ) && let Some(reached_parent_handle) = collider_set[reached_handle].parent()
          && reached_parent_handle == player_handle
        {
          EnemyDecision {
            movement_force,
            ..EnemyDecision::default(
              handle,
              Enemy::Sniper(Self {
                state: EnemySniperState::Cooldown(BALANCING.enemies.sniper.cooldown_initial_frames),
              }),
            )
          }
        } else {
          EnemyDecision {
            movement_force,
            ..EnemyDecision::default(
              handle,
              Enemy::Sniper(Self {
                state: EnemySniperState::Idle,
              }),
            )
          }
        }
      }
      EnemySniperState::Shooting => EnemyDecision {
        movement_force,
        angvel: Some(angvel),
        weapon_outputs: {
          let collider = ColliderBuilder::ball(0.08)
            .mass(BALANCING.enemies.sniper.collider_mass)
            .collision_groups(ENEMY_PROJECTILE_INTERACTION_GROUPS)
            .build();

          let angle = PI - self_rigid_body.rotation().angle();

          vec![WeaponOutput {
            component_set: ComponentSet::new().insert(SimpleSprite {
              kind: sprite::SniperProjectile,
            }),
            damage: BALANCING.enemies.sniper.projectile_damage,
            ..WeaponOutput::default(WeaponOutputKind::Projectile(Projectile {
              initial_impulse: PhysicsVector::from_vec(
                distance_projection_physics(angle, BALANCING.enemies.sniper.shooting_force)
                  .into_vec(),
              ),
              ..Projectile::default(collider)
            }))
          }]
        },
        ..EnemyDecision::default(
          handle,
          Enemy::Sniper(Self {
            state: EnemySniperState::Cooldown(BALANCING.enemies.sniper.cooldown_initial_frames),
          }),
        )
      },
      EnemySniperState::Cooldown(frames_left) => {
        if frames_left > 0 {
          EnemyDecision {
            movement_force,
            angvel: Some(angvel),
            ..EnemyDecision::default(
              handle,
              Enemy::Sniper(Self {
                state: EnemySniperState::Cooldown(frames_left - 1),
              }),
            )
          }
        } else {
          EnemyDecision {
            movement_force,
            angvel: Some(angvel),
            ..EnemyDecision::default(
              handle,
              Enemy::Sniper(Self {
                state: EnemySniperState::Shooting,
              }),
            )
          }
        }
      }
    }
  }
}

#[derive(Clone)]
pub enum EnemySniperGeneratorState {
  Idle,
  Generating(i32),
  Cooldown(i32),
}

#[derive(Clone)]
pub struct EnemySniperGenerator {
  state: EnemySniperGeneratorState,
}

impl EnemySniperGenerator {
  pub fn new() -> Self {
    Self {
      state: EnemySniperGeneratorState::Idle,
    }
  }

  pub fn behavior(
    &self,
    handle: RigidBodyHandle,
    player_handle: RigidBodyHandle,
    collider_set: &ColliderSet,
    rigid_body_set: &RigidBodySet,
    query_pipeline: &QueryPipeline,
    rng: &RandGenerator,
  ) -> EnemyDecision {
    let player_rigid_body = &rigid_body_set[player_handle];
    let player_translation = player_rigid_body.translation();
    let self_rigid_body = &rigid_body_set[handle];
    let self_translation = self_rigid_body.translation();
    let direction_to_player = player_translation - self_translation;

    match self.state {
      EnemySniperGeneratorState::Idle => {
        if let Some((reached_handle, _)) = query_pipeline.cast_ray(
          &Ray::new((*self_translation).into(), direction_to_player),
          BALANCING.enemies.sniper.aggro_range,
          true,
        ) && let Some(reached_parent_handle) = collider_set[reached_handle].parent()
          && reached_parent_handle == player_handle
        {
          EnemyDecision {
            ..EnemyDecision::default(
              handle,
              Enemy::SniperGenerator(Self {
                state: EnemySniperGeneratorState::Generating(
                  BALANCING.enemies.sniper_generator.generating_initial_frames,
                ),
              }),
            )
          }
        } else {
          EnemyDecision {
            ..EnemyDecision::default(
              handle,
              Enemy::SniperGenerator(Self {
                state: EnemySniperGeneratorState::Idle,
              }),
            )
          }
        }
      }
      EnemySniperGeneratorState::Generating(frames_left) => {
        if frames_left > 0 {
          let enemies_to_spawn =
            if frames_left % BALANCING.enemies.sniper_generator.generating_interval() == 0 {
              let rng_angle = rng.gen_range(0.0, 2.0 * PI);
              let initial_force = distance_projection_physics(
                rng_angle,
                BALANCING.enemies.sniper_generator.generating_initial_force,
              )
              .into_vec();
              vec![EnemyDecisionEnemySpawn {
                initial_force,
                enemy_spawn: EnemySpawn::new(EnemySpawnEnemy::Sniper, *self_translation, 0.0, None),
              }]
            } else {
              vec![]
            };
          EnemyDecision {
            enemies_to_spawn,
            ..EnemyDecision::default(
              handle,
              Enemy::SniperGenerator(Self {
                state: EnemySniperGeneratorState::Generating(frames_left - 1),
              }),
            )
          }
        } else {
          EnemyDecision {
            ..EnemyDecision::default(
              handle,
              Enemy::SniperGenerator(Self {
                state: EnemySniperGeneratorState::Cooldown(
                  BALANCING.enemies.sniper_generator.cooldown_initial_frames,
                ),
              }),
            )
          }
        }
      }
      EnemySniperGeneratorState::Cooldown(frames_left) => {
        if frames_left > 0 {
          EnemyDecision {
            ..EnemyDecision::default(
              handle,
              Enemy::SniperGenerator(Self {
                state: EnemySniperGeneratorState::Cooldown(frames_left - 1),
              }),
            )
          }
        } else {
          EnemyDecision {
            ..EnemyDecision::default(
              handle,
              Enemy::SniperGenerator(Self {
                state: EnemySniperGeneratorState::Idle,
              }),
            )
          }
        }
      }
    }
  }
}

#[derive(Clone)]
pub struct EnemyLaserGate {
  target_rotation_angle: f32,
  parent_enemy: Option<Rc<Enemy>>,
}

impl EnemyLaserGate {
  pub fn new(rigid_body: &RigidBody) -> Self {
    Self {
      target_rotation_angle: rigid_body.rotation().angle(),
      parent_enemy: None,
    }
  }

  pub fn behavior(&self, handle: RigidBodyHandle, rigid_body_set: &RigidBodySet) -> EnemyDecision {
    let weapon_output = WeaponOutput {
      damage: BALANCING.enemies.laser_gate.damage,
      status_effects: list![(
        StatusEffect::Deteriorate,
        BALANCING.enemies.laser_gate.deteriorate_apply_amount
      )],
      ..WeaponOutput::default(WeaponOutputKind::Beam(Beam {
        angle: 0.0,
        thickness: BALANCING.enemies.laser_gate.beam_thickness,
      }))
    };

    let rigid_body = &rigid_body_set[handle];

    EnemyDecision {
      weapon_outputs: vec![weapon_output],
      movement_force: stop_linvel(100.0, rigid_body) * rigid_body.mass(),
      angvel: Some(rotate_angvel_to_target(
        1.0,
        rigid_body,
        self.target_rotation_angle,
      )),
      ..EnemyDecision::default(handle, Enemy::LaserGate(self.clone()))
    }
  }
}

pub fn calculate_lead_direction(
  target_relative_position: Vector2<f32>,
  target_relative_velocity: Vector2<f32>,
  bullet_speed: f32,
) -> Option<Vector2<f32>> {
  let a = target_relative_velocity.dot(&target_relative_velocity) - bullet_speed.powi(2);
  let b = 2.0 * target_relative_position.dot(&target_relative_velocity);
  let c = target_relative_position.dot(&target_relative_position);

  let discriminant = b * b - 4.0 * a * c;

  if discriminant < 0.0 {
    return None;
  }

  let sqrt_disc = discriminant.sqrt();
  let delta_times = [(-b + sqrt_disc) / (2.0 * a), (-b - sqrt_disc) / (2.0 * a)];

  let delta_time = delta_times
    .iter()
    .filter(|&&dt| dt > 0.0)
    .reduce(|dt1, dt2| if dt1 < dt2 { dt1 } else { dt2 });

  delta_time.map(|&delta_time| {
    (target_relative_position + (target_relative_velocity * delta_time))
      / (bullet_speed * delta_time)
  })
}

pub fn stop_linvel(move_speed: f32, rigid_body: &RigidBody) -> Vector2<f32> {
  if rigid_body.linvel().magnitude() > move_speed {
    -rigid_body.linvel().normalize() * move_speed
  } else {
    -rigid_body.linvel()
  }
}

pub fn rotate_angvel_to_target(force_mod: f32, rigid_body: &RigidBody, target_angle: f32) -> f32 {
  let target_angle = target_angle % (2.0 * PI);
  let current_angle = rigid_body.rotation().angle() % (2.0 * PI);
  let current_angle = if target_angle - current_angle > PI {
    current_angle + (2.0 * PI)
  } else if target_angle - current_angle < -PI {
    current_angle - (2.0 * PI)
  } else {
    current_angle
  };

  let angular_difference = target_angle - current_angle;

  if angular_difference.abs() < force_mod / 60.0 {
    0.0
  } else if angular_difference < 0.0 {
    -force_mod
  } else {
    force_mod
  }
}

pub fn rotate_angle_to_target(current_angle: f32, target_angle: f32, increment: f32) -> f32 {
  let target_angle = target_angle % (2.0 * PI);
  let current_angle = current_angle % (2.0 * PI);

  let angular_difference = target_angle - current_angle;
  let angular_difference = if angular_difference > PI {
    angular_difference - (2.0 * PI)
  } else if angular_difference < -PI {
    angular_difference + (2.0 * PI)
  } else {
    angular_difference
  };

  if angular_difference.abs() < increment {
    angular_difference
  } else if angular_difference < 0.0 {
    -increment
  } else {
    increment
  }
}

pub fn detect_player_los(
  rigid_body_set: &RigidBodySet,
  player_handle: RigidBodyHandle,
  self_handle: RigidBodyHandle,
  query_pipeline: &QueryPipeline,
  collider_set: &ColliderSet,
) -> bool {
  let player_translation = rigid_body_set[player_handle].translation();
  let self_rigid_body = &rigid_body_set[self_handle];

  let self_translation = self_rigid_body.translation();

  let direction_to_player = player_translation - self_translation;

  if let Some((reached_handle, _)) = query_pipeline.cast_ray(
    &Ray::new((*self_translation).into(), direction_to_player),
    BALANCING.enemies.goblin.aggro_range,
    true,
  ) && let Some(reached_parent_handle) = collider_set[reached_handle].parent()
    && reached_parent_handle == player_handle
  {
    true
  } else {
    false
  }
}
