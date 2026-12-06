use std::{env::current_dir, fs, path::Path, sync::LazyLock};

use macroquad::{color::Color, math::Vec4};
use serde::Deserialize;

use crate::{
  ecs::StatusEffectsBalancing,
  graphics::{ColorPalette, ColorPalettePresets, VIRTUAL_PIXEL_FACTOR},
};

/**
 * Loads balancing data from assets/balancing.json
 *
 * Stores it in a static singleton object `BALANCING`
 */

#[derive(Deserialize)]
pub struct PlayerBalancing {
  pub size: f32,
  pub acceleration_mod: f32,
  pub missile_explosion_strength: f32,
  pub missile_damage: f32,
}

#[derive(Deserialize)]
pub struct StatusEffectBalancing {
  pub steps: i32,
}

#[derive(Deserialize)]
pub struct GoblinBalancing {
  pub damage: f32,
  pub aggro_range: f32,
  pub lunge_force: f32,
  pub lunge_angvel: f32,
  pub max_lunge_distance: f32,
  pub slowing_frames: i32,
  pub recovering_frames: i32,
  pub destroy_effect_duration: i32,
}

impl GoblinBalancing {
  pub fn slowing_force(&self) -> f32 {
    self.lunge_force / self.slowing_frames as f32
  }
}

#[derive(Deserialize)]
pub struct ImpBalancing {
  pub width: f32,
  pub height: f32,
  pub sprite_to_ball_frame_count: i32,
  pub sprite_ball_frame_count: i32,
  pub aggro_range: f32,
  pub moving_initial_frames: i32,
  pub shooting_cooldown_initial_frames: i32,
  pub move_force: f32,
  pub move_distance: f32,
  pub projectile_speed: f32,
  pub projectile_damage: f32,
  pub destroy_effect_duration: i32,
}

#[derive(Deserialize)]
pub struct AraneaBalancing {
  pub collider_side_length: f32,
  pub launch_force: f32,
  pub stopping_frames: i32,
  pub detaching_initial_frames: i32,
  pub cooldown_initial_frames: i32,
  pub shooting_force: f32,
  pub projectile_damage: f32,
  pub hold_force: f32,
}

impl AraneaBalancing {
  pub fn stopping_force(&self) -> f32 {
    self.launch_force / self.stopping_frames as f32
  }
}

#[derive(Deserialize)]
pub struct AraneaQueenBalancing {
  pub max_health: f32,
  pub status_effect_threshold: f32,
  pub contact_damage: f32,
  pub colliders_side_length: f32,
  pub launch_starting_frames: i32,
  pub launch_force: f32,
  pub stopping_frames: i32,
  pub spraying_speed: f32,
  pub num_spraying: i32,
  pub spray_interval: i32,
  pub first_launch_spraying_frames: i32,
  pub first_launch_cooldown_frames: i32,
  pub phase_1_chance_of_egg_launch: f32,
  pub phase_1_spraying_frames: i32,
  pub phase_1_launch_to_egg_cooldown_frames: i32,
  pub phase_1_launch_to_player_cooldown_frames: i32,
  pub phase_2_chance_of_egg_launch: f32,
  pub phase_2_spraying_frames: i32,
  pub phase_2_launch_to_egg_cooldown_frames: i32,
  pub phase_2_launch_to_player_cooldown_frames: i32,
  pub phase_2_bounce_cooldown_frames: i32,
  pub phase_2_max_num_bounces: i32,
  pub destroy_effect_duration: i32,
}

impl AraneaQueenBalancing {
  pub fn stopping_force(&self) -> f32 {
    self.launch_force / self.stopping_frames as f32
  }
}

#[derive(Deserialize)]
pub struct DefenderBalancing {
  pub damage: f32,
  pub shoot_force: f32,
  pub aggro_range: f32,
  pub hold_force: f32,
  pub waking_up_frames: i32,
  pub cooldown_initial_frames: i32,
  pub ease_period: f32,
}

#[derive(Deserialize)]
pub struct DefenderPrimeBalancing {
  pub body_damage: f32,
  pub projectile_damage: f32,
  pub max_health: f32,
  pub shoot_force: f32,
  pub destroy_effect_duration: i32,
  pub status_effect_threshold: f32,
  pub burst_num_shots: i32,
  pub mid_burst_cooldown_frames: i32,
  pub between_burst_cooldown_frames: i32,
  pub projectile_radius: f32,
  pub seeker_spawn_cooldown_frames: i32,
  pub seeker_spawn_ready_frames: i32,
  pub seeker_spawn_position_offset: f32,
}

#[derive(Deserialize)]
pub struct SeekerBalancing {
  pub speed_cap: f32,
  pub speed: f32,
  pub max_health: f32,
  pub destroy_effect_duration: i32,
  pub collider_side_length: f32,
}

#[derive(Deserialize)]
pub struct SeekerGeneratorBalancing {
  pub initial_force: f32,
  pub spawn_cooldown: i32,
}

#[derive(Deserialize)]
pub struct SniperBalancing {
  pub aggro_range: f32,
  pub cooldown_initial_frames: i32,
  pub projectile_damage: f32,
  pub shooting_force: f32,
  pub hold_force: f32,
  pub collider_side_length: f32,
  pub collider_mass: f32,
  pub rotation_force: f32,
}

#[derive(Deserialize)]
pub struct SniperGeneratorBalancing {
  pub generating_initial_frames: i32,
  pub num_snipers_generated: i32,
  pub cooldown_initial_frames: i32,
  pub generating_initial_force: f32,
}

impl SniperGeneratorBalancing {
  pub fn generating_interval(&self) -> i32 {
    self.generating_initial_frames / self.num_snipers_generated
  }
}

#[derive(Deserialize)]
pub struct LaserGateBalancing {
  pub health: f32,
  pub damage: f32,
  pub deteriorate_apply_amount: f32,
  pub beam_thickness: f32,
}

#[derive(Deserialize)]
pub struct DanglerBalancing {
  pub attach_next_initial_frames: i32,
  pub detach_prev_initial_frames: i32,
  pub cooldown_initial_frames: i32,
  pub burst_cooldown_initial_frames: i32,
  pub shots_per_burst: i32,
  pub projectile_damage: f32,
  pub projectile_initial_force: f32,
  pub gun_angle_increment: f32,
}

#[derive(Deserialize)]
pub struct EnemyBalancing {
  pub goblin: GoblinBalancing,
  pub imp: ImpBalancing,
  pub aranea: AraneaBalancing,
  pub aranea_queen: AraneaQueenBalancing,
  pub defender: DefenderBalancing,
  pub defender_prime: DefenderPrimeBalancing,
  pub seeker: SeekerBalancing,
  pub seeker_generator: SeekerGeneratorBalancing,
  pub sniper: SniperBalancing,
  pub sniper_generator: SniperGeneratorBalancing,
  pub laser_gate: LaserGateBalancing,
  pub dangler: DanglerBalancing,
}

#[derive(Deserialize)]
pub struct PlasmaBalancing {
  pub base_speed: f32,
}

#[derive(Deserialize)]
pub struct WeaponBalancing {
  pub plasma: PlasmaBalancing,
}

#[derive(Deserialize)]
pub struct ManaTankBalancing {
  pub capacity: f32,
  pub recharge_rate: f32,
}

#[derive(Deserialize)]
pub struct BoostBalancing {
  pub force_mod: f32,
  pub mana_use: f32,
  pub max_cooldown: f32,
}

#[derive(Deserialize)]
pub struct AbilityBalancing {
  pub mana_tanks: ManaTankBalancing,
  pub boost: BoostBalancing,
}

#[derive(Deserialize)]
pub struct ColorPaletteConfig {
  pub color_1: [f32; 4],
  pub color_2: [f32; 4],
  pub color_3: [f32; 4],
  pub color_4: [f32; 4],
}

impl ColorPaletteConfig {
  pub fn to_color_palette(&self) -> ColorPalette {
    ColorPalette {
      color_1: Color::from_vec(Vec4::from_array(self.color_1)),
      color_2: Color::from_vec(Vec4::from_array(self.color_2)),
      color_3: Color::from_vec(Vec4::from_array(self.color_3)),
      color_4: Color::from_vec(Vec4::from_array(self.color_4)),
    }
  }
}

#[derive(Deserialize)]
pub struct GraphicsConfig {
  pub hitstop_enabled: bool,
  pub rounding_factor: f32,
  pub scaling_factor: f32,
  pub gravity_particle_effect_chance: f32,
  pub gravity_particle_effect_speed: f32,
  pub gravity_particle_effect_lifetime: i64,
  pub explosion_frames: i64,
  pub color_palette_override: Option<ColorPaletteConfig>,
  pub color_palette_preset: ColorPalettePresets,
  pub camera_deadzone: f32,
  pub enemy_offscreen_indicator_min_distance: f32,
  pub enemy_offscreen_indicator_max_distance: f32,
  pub enemy_offscreen_indicator_max_enemy_distance: f32,
}

impl GraphicsConfig {
  pub fn adjusted_scaling(&self) -> f32 {
    8.0 * VIRTUAL_PIXEL_FACTOR
  }
}

#[derive(Deserialize)]
pub struct DebugConfig {
  pub show_colliders: bool,
}

#[derive(Deserialize)]
pub struct Balancing {
  pub player: PlayerBalancing,
  pub status_effects: StatusEffectsBalancing,
  pub enemies: EnemyBalancing,
  pub weapons: WeaponBalancing,
  pub abilities: AbilityBalancing,
  pub graphics_config: GraphicsConfig,
  pub debug: DebugConfig,
}

const BALANCING_PATH: &str = "assets/balancing.json";

pub static BALANCING: LazyLock<Balancing> = LazyLock::new(|| {
  serde_json::from_str(
    &fs::read_to_string(Path::new(&current_dir().unwrap()).join(BALANCING_PATH)).unwrap(),
  )
  .expect("JSON was not well-formatted")
});
