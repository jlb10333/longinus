use std::rc::Rc;

use macroquad::{
  math::{Rect, Vec2},
  prelude::Material,
  texture::Texture2D,
};
use rapier2d::geometry::ColliderHandle;

use crate::{
  SpriteTextures,
  combat::WeaponModuleKind,
  easing::Easing,
  load_map::MapAbilityType,
  physics::PhysicsSystem,
  units::{PhysicsVector, UnitConvert2},
};

#[derive(Clone)]
pub struct SpriteToDraw {
  pub texture: Rc<Texture2D>,
  pub source: Rect,
  pub offset: Option<Vec2>,
  pub material: Option<Material>,
  pub z_position: Option<f32>,
  pub rotation: Option<f32>,
}

impl SpriteToDraw {
  pub fn default(texture: &Texture2D, source: Rect) -> Self {
    Self {
      texture: Rc::new(texture.weak_clone()),
      source,
      offset: None,
      material: None,
      z_position: None,
      rotation: None,
    }
  }

  pub fn with_material(&self, material: Option<Material>) -> Self {
    Self {
      material,
      ..self.clone()
    }
  }

  pub fn with_rotation(&self, rotation: f32) -> Self {
    Self {
      rotation: Some(rotation),
      ..self.clone()
    }
  }
}

#[derive(Clone)]
pub enum SimpleSpriteTextureKind {
  Player,
  PlasmaProjectile,
  MissileProjectile,
  ImpProjectile,
  AraneaQueenProjectile,
  Beam(i32, PhysicsVector),
  SniperProjectile,
  HealthTankPickup,
  ManaTankPickup,
  WeaponModulePickup,
  AbilityPickup(MapAbilityType),
  BreakableTile,
  Block(PhysicsVector),
  AngelicBlock(PhysicsVector),
  HealthPickup,
  ManaPickup,
  LaserGate,
  Seeker,
  AraneaEgg,
  Explosion(Easing<f32>),
  SavePoint,
  Chain(ColliderHandle),
  DefenderPrimeBody,
}

pub use SimpleSpriteTextureKind::*;

pub fn get_sprites_to_draw(
  kind: &SimpleSpriteTextureKind,
  physics_system: &PhysicsSystem,
  game_textures: &SpriteTextures,
) -> Vec<SpriteToDraw> {
  let frame_count = physics_system.frame_count;

  match kind {
    Player => player(game_textures),
    PlasmaProjectile => plasma_projectile(game_textures),
    MissileProjectile => missile_projectile(game_textures),
    Beam(index, dimension) => beam(*index, dimension, game_textures),
    ImpProjectile => imp_projectile(game_textures),
    AraneaQueenProjectile => aranea_queen_projectile(game_textures),
    SniperProjectile => sniper_projectile(game_textures),
    HealthTankPickup => health_tank_pickup(game_textures),
    ManaTankPickup => mana_tank_pickup(frame_count, game_textures),
    WeaponModulePickup => weapon_module_pickup(game_textures),
    AbilityPickup(kind) => match kind {
      MapAbilityType::Boost => boost_ability_pickup(game_textures),
      MapAbilityType::Chain => chain_ability_pickup(game_textures),
    },
    BreakableTile => breakable_tile(game_textures),
    Block(dimensions) => block(dimensions, game_textures),
    AngelicBlock(dimensions) => angelic_block(dimensions, game_textures),
    HealthPickup => health_pickup(game_textures),
    ManaPickup => mana_pickup(game_textures),
    LaserGate => laser_gate(game_textures),
    Seeker => seeker(game_textures),
    AraneaEgg => aranea_egg(game_textures),
    Explosion(easing) => explosion((easing.at(frame_count as f32) * 5.0) as i32, game_textures),
    SavePoint => save_point((frame_count as i32 / 15) % 5, game_textures),
    Chain(collider_handle) => {
      let dimensions = PhysicsVector::from_vec(
        physics_system.collider_set[*collider_handle]
          .shape()
          .as_cuboid()
          .unwrap()
          .half_extents
          * 2.0,
      );
      chain(&dimensions, game_textures)
    }
    DefenderPrimeBody => defender_prime_body(game_textures),
  }
}

pub fn player(game_textures: &SpriteTextures) -> Vec<SpriteToDraw> {
  vec![SpriteToDraw::default(
    &game_textures.player_texture,
    Rect {
      x: 0.0,
      y: 0.0,
      w: 8.0,
      h: 8.0,
    },
  )]
}

pub fn plasma_projectile(game_textures: &SpriteTextures) -> Vec<SpriteToDraw> {
  vec![SpriteToDraw::default(
    &game_textures.projectile_textures.plasma_texture,
    Rect {
      x: 0.0,
      y: 0.0,
      w: 8.0,
      h: 8.0,
    },
  )]
}

pub fn missile_projectile(game_textures: &SpriteTextures) -> Vec<SpriteToDraw> {
  vec![SpriteToDraw::default(
    &game_textures.projectile_textures.missile_texture,
    Rect {
      x: 0.0,
      y: 0.0,
      w: 8.0,
      h: 8.0,
    },
  )]
}

pub fn beam(
  index: i32,
  dimensions: &PhysicsVector,
  game_textures: &SpriteTextures,
) -> Vec<SpriteToDraw> {
  let offset = Vec2 {
    x: 0.0,
    y: index as f32 * 24.0,
  };
  tiled_sprites_to_draw(
    dimensions,
    &game_textures.projectile_textures.beam_texture,
    Some(offset),
    None,
  )
}

pub fn imp_projectile(game_textures: &SpriteTextures) -> Vec<SpriteToDraw> {
  vec![SpriteToDraw::default(
    &game_textures.projectile_textures.imp_projectile_texture,
    Rect {
      x: 0.0,
      y: 0.0,
      w: 8.0,
      h: 8.0,
    },
  )]
}

pub fn aranea_queen_projectile(game_textures: &SpriteTextures) -> Vec<SpriteToDraw> {
  vec![SpriteToDraw::default(
    &game_textures
      .projectile_textures
      .aranea_queen_projectile_texture,
    Rect {
      x: 0.0,
      y: 0.0,
      w: 8.0,
      h: 8.0,
    },
  )]
}

pub fn sniper_projectile(game_textures: &SpriteTextures) -> Vec<SpriteToDraw> {
  vec![SpriteToDraw::default(
    &game_textures.projectile_textures.sniper_projectile_texture,
    Rect {
      x: 0.0,
      y: 0.0,
      w: 8.0,
      h: 8.0,
    },
  )]
}

pub fn defender_prime_body(game_textures: &SpriteTextures) -> Vec<SpriteToDraw> {
  vec![SpriteToDraw::default(
    &game_textures.enemy_textures.defender_prime_texture,
    Rect {
      x: 0.0,
      y: 0.0,
      w: 48.0,
      h: 48.0,
    },
  )]
}

pub fn enemy_offscreen(game_textures: &SpriteTextures) -> Vec<SpriteToDraw> {
  vec![SpriteToDraw {
    z_position: Some(-20.0),
    ..SpriteToDraw::default(
      &game_textures.ui_textures.enemy_offscreen_texture,
      Rect {
        x: 0.0,
        y: 0.0,
        w: 9.0,
        h: 9.0,
      },
    )
  }]
}

pub fn health_tank_pickup(game_textures: &SpriteTextures) -> Vec<SpriteToDraw> {
  vec![SpriteToDraw::default(
    &game_textures.pickup_textures.health_tank_texture,
    Rect {
      x: 0.0,
      y: 0.0,
      w: 16.0,
      h: 16.0,
    },
  )]
}

pub fn mana_tank_pickup(frame_count: i64, game_textures: &SpriteTextures) -> Vec<SpriteToDraw> {
  draw_from_sprite_sheet(
    (frame_count / 30) as i32 % 3,
    SpriteSheetArgs {
      width: 16,
      height: 16,
      num_columns: 2,
      num_sprites: 3,
      offset: None,
      z_position: None,
    },
    &game_textures.pickup_textures.mana_tank_texture,
  )
}

#[derive(Clone, Copy)]
pub enum BarCellStatus {
  Empty,
  Half,
  Full,
}
pub fn bar_cell(status: BarCellStatus, game_textures: &SpriteTextures) -> Vec<SpriteToDraw> {
  draw_from_sprite_sheet(
    match status {
      BarCellStatus::Empty => 0,
      BarCellStatus::Half => 1,
      BarCellStatus::Full => 2,
    },
    SpriteSheetArgs {
      width: 8,
      height: 8,
      num_columns: 2,
      num_sprites: 3,
      offset: None,
      z_position: None,
    },
    &game_textures.ui_textures.bar_cell_texture,
  )
}

pub fn weapon_module_pickup(game_textures: &SpriteTextures) -> Vec<SpriteToDraw> {
  vec![SpriteToDraw::default(
    &game_textures.pickup_textures.weapon_module_texture,
    Rect {
      x: 0.0,
      y: 0.0,
      w: 16.0,
      h: 16.0,
    },
  )]
}

pub fn health_pickup(game_textures: &SpriteTextures) -> Vec<SpriteToDraw> {
  vec![SpriteToDraw::default(
    &game_textures.pickup_textures.health_pickup_texture,
    Rect {
      x: 0.0,
      y: 0.0,
      w: 8.0,
      h: 8.0,
    },
  )]
}

pub fn mana_pickup(game_textures: &SpriteTextures) -> Vec<SpriteToDraw> {
  vec![SpriteToDraw::default(
    &game_textures.pickup_textures.mana_pickup_texture,
    Rect {
      x: 0.0,
      y: 0.0,
      w: 8.0,
      h: 8.0,
    },
  )]
}

pub fn boost_ability_pickup(game_textures: &SpriteTextures) -> Vec<SpriteToDraw> {
  vec![SpriteToDraw::default(
    &game_textures.pickup_textures.boost_ability_pickup_texture,
    Rect {
      x: 0.0,
      y: 0.0,
      w: 16.0,
      h: 16.0,
    },
  )]
}

pub fn chain_ability_pickup(game_textures: &SpriteTextures) -> Vec<SpriteToDraw> {
  vec![SpriteToDraw::default(
    &game_textures.pickup_textures.chain_ability_pickup_texture,
    Rect {
      x: 0.0,
      y: 0.0,
      w: 16.0,
      h: 16.0,
    },
  )]
}

pub fn breakable_tile(game_textures: &SpriteTextures) -> Vec<SpriteToDraw> {
  vec![SpriteToDraw::default(
    &game_textures.breakable_tile_texture,
    Rect {
      x: 0.0,
      y: 0.0,
      w: 8.0,
      h: 8.0,
    },
  )]
}

pub fn block(dimensions: &PhysicsVector, game_textures: &SpriteTextures) -> Vec<SpriteToDraw> {
  tiled_sprites_to_draw(
    dimensions,
    &game_textures.block_textures.block_texture,
    None,
    None,
  )
}

pub fn angelic_block(
  dimensions: &PhysicsVector,
  game_textures: &SpriteTextures,
) -> Vec<SpriteToDraw> {
  tiled_sprites_to_draw(
    dimensions,
    &game_textures.block_textures.angelic_block_texture,
    None,
    None,
  )
}

pub fn chain(dimensions: &PhysicsVector, game_textures: &SpriteTextures) -> Vec<SpriteToDraw> {
  tiled_sprites_to_draw(
    dimensions,
    &game_textures.ability_textures.chain_texture,
    None,
    Some(-10.0),
  )
}

pub fn chain_mount_point_selection(
  index: i32,
  game_textures: &SpriteTextures,
) -> Vec<SpriteToDraw> {
  draw_from_sprite_sheet(
    index,
    SpriteSheetArgs {
      num_sprites: 6,
      num_columns: 2,
      width: 24,
      height: 24,
      offset: None,
      z_position: Some(-10.0),
    },
    &game_textures
      .ability_textures
      .chain_mount_point_selection_texture,
  )
}

pub fn touch_sensor_activated(
  dimensions: &PhysicsVector,
  game_textures: &SpriteTextures,
) -> Vec<SpriteToDraw> {
  tiled_sprites_to_draw(
    dimensions,
    &game_textures
      .activator_textures
      .touch_sensor_activated_texture,
    None,
    None,
  )
}

pub fn touch_sensor_deactivated(
  dimensions: &PhysicsVector,
  game_textures: &SpriteTextures,
) -> Vec<SpriteToDraw> {
  tiled_sprites_to_draw(
    dimensions,
    &game_textures
      .activator_textures
      .touch_sensor_deactivated_texture,
    None,
    None,
  )
}

pub fn goblin(index: i32, game_textures: &SpriteTextures) -> Vec<SpriteToDraw> {
  draw_from_sprite_sheet(
    index,
    SpriteSheetArgs {
      num_sprites: 2,
      num_columns: 1,
      width: 16,
      height: 16,
      offset: None,
      z_position: None,
    },
    &game_textures.enemy_textures.goblin_texture,
  )
}

pub fn imp(index: i32, game_textures: &SpriteTextures) -> Vec<SpriteToDraw> {
  draw_from_sprite_sheet(
    index,
    SpriteSheetArgs {
      num_sprites: 6,
      num_columns: 2,
      width: 32,
      height: 32,
      offset: None,
      z_position: None,
    },
    &game_textures.enemy_textures.imp_texture,
  )
}

pub fn aranea(index: i32, game_textures: &SpriteTextures) -> Vec<SpriteToDraw> {
  draw_from_sprite_sheet(
    index,
    SpriteSheetArgs {
      num_sprites: 7,
      num_columns: 3,
      width: 32,
      height: 32,
      offset: None,
      z_position: None,
    },
    &game_textures.enemy_textures.aranea_texture,
  )
}

pub fn aranea_queen(index: i32, game_textures: &SpriteTextures) -> Vec<SpriteToDraw> {
  draw_from_sprite_sheet(
    index,
    SpriteSheetArgs {
      num_sprites: 5,
      num_columns: 2,
      width: 48,
      height: 48,
      offset: None,
      z_position: None,
    },
    &game_textures.enemy_textures.aranea_queen_texture,
  )
}

pub fn aranea_egg(game_textures: &SpriteTextures) -> Vec<SpriteToDraw> {
  vec![SpriteToDraw::default(
    &game_textures.enemy_textures.aranea_egg_texture,
    Rect {
      x: 0.0,
      y: 0.0,
      w: 16.0,
      h: 16.0,
    },
  )]
}

pub fn dangler(game_textures: &SpriteTextures) -> Vec<SpriteToDraw> {
  vec![SpriteToDraw::default(
    &game_textures.enemy_textures.dangler_texture,
    Rect {
      x: 0.0,
      y: 0.0,
      w: 16.0,
      h: 16.0,
    },
  )]
}

pub fn dangler_gun(game_textures: &SpriteTextures) -> Vec<SpriteToDraw> {
  vec![SpriteToDraw::default(
    &game_textures.enemy_textures.dangler_gun_texture,
    Rect {
      x: 0.0,
      y: 0.0,
      w: 16.0,
      h: 16.0,
    },
  )]
}

pub fn sniper(index: i32, game_textures: &SpriteTextures) -> Vec<SpriteToDraw> {
  draw_from_sprite_sheet(
    index,
    SpriteSheetArgs {
      num_sprites: 5,
      num_columns: 2,
      width: 16,
      height: 16,
      offset: None,
      z_position: None,
    },
    &game_textures.enemy_textures.sniper_texture,
  )
}

pub fn defender(index: i32, game_textures: &SpriteTextures) -> Vec<SpriteToDraw> {
  draw_from_sprite_sheet(
    index,
    SpriteSheetArgs {
      num_sprites: 11,
      num_columns: 3,
      width: 24,
      height: 24,
      offset: None,
      z_position: None,
    },
    &game_textures.enemy_textures.defender_texture,
  )
}

pub fn explosion(index: i32, game_textures: &SpriteTextures) -> Vec<SpriteToDraw> {
  draw_from_sprite_sheet(
    index,
    SpriteSheetArgs {
      num_sprites: 5,
      num_columns: 2,
      width: 32,
      height: 32,
      offset: None,
      z_position: None,
    },
    &game_textures.effect_textures.explosion_texture,
  )
}

pub fn save_point(index: i32, game_textures: &SpriteTextures) -> Vec<SpriteToDraw> {
  draw_from_sprite_sheet(
    index,
    SpriteSheetArgs {
      num_sprites: 5,
      num_columns: 2,
      width: 24,
      height: 24,
      offset: None,
      z_position: None,
    },
    &game_textures.save_point_texture,
  )
}

pub fn gravity_particle(game_textures: &SpriteTextures) -> Vec<SpriteToDraw> {
  vec![SpriteToDraw {
    z_position: Some(-5.0),
    offset: Some(Vec2 { x: 0.5, y: 0.5 }),
    ..SpriteToDraw::default(
      &game_textures.effect_textures.gravity_particle_texture,
      Rect {
        x: 0.0,
        y: 0.0,
        w: 5.0,
        h: 5.0,
      },
    )
  }]
}

pub fn laser_gate(game_textures: &SpriteTextures) -> Vec<SpriteToDraw> {
  vec![SpriteToDraw::default(
    &game_textures.enemy_textures.laser_gate_texture,
    Rect {
      x: 0.0,
      y: 0.0,
      w: 8.0,
      h: 8.0,
    },
  )]
}

pub fn seeker(game_textures: &SpriteTextures) -> Vec<SpriteToDraw> {
  vec![SpriteToDraw::default(
    &game_textures.enemy_textures.seeker_texture,
    Rect {
      x: 0.0,
      y: 0.0,
      w: 16.0,
      h: 16.0,
    },
  )]
}

pub fn module(
  game_textures: &SpriteTextures,
  module: Option<WeaponModuleKind>,
) -> Vec<SpriteToDraw> {
  let textures = &game_textures.ui_textures.module_textures;
  let texture = module.map_or(&textures.module_empty_texture, |module| match module {
    WeaponModuleKind::DoubleDamage75Freq => &textures.module_double_damage_75_freq_texture,
    WeaponModuleKind::DoubleFreq75Damage => &textures.module_double_freq_75_damage_texture,
    WeaponModuleKind::FortyFiveSlot => &textures.module_fortyfive_slot_texture,
    WeaponModuleKind::Front2Slot => &textures.module_front_2_slot_texture,
    WeaponModuleKind::ManaCost => &textures.module_mana_cost_texture,
    WeaponModuleKind::ManaFree => &textures.module_mana_free_texture,
    WeaponModuleKind::MirrorSlot => &textures.module_mirror_slot_texture,
    WeaponModuleKind::Missile => &textures.module_missile_texture,
    WeaponModuleKind::Plasma => &textures.module_plasma_texture,
    WeaponModuleKind::SideSlot => &textures.module_side_slot_texture,
    WeaponModuleKind::StatusDeteriorate => &textures.module_status_deteriorate_texture,
    WeaponModuleKind::StatusVulnerable => &textures.module_status_vulnerable_texture,
    WeaponModuleKind::StatusWeakness => &textures.module_status_weakness_texture,
  });

  vec![SpriteToDraw::default(
    texture,
    Rect {
      x: 0.0,
      y: 0.0,
      w: 8.0,
      h: 8.0,
    },
  )]
}

pub fn module_cursor(game_textures: &SpriteTextures) -> Vec<SpriteToDraw> {
  vec![SpriteToDraw::default(
    &game_textures
      .ui_textures
      .module_textures
      .module_cursor_texture,
    Rect {
      x: 0.0,
      y: 0.0,
      w: 8.0,
      h: 8.0,
    },
  )]
}

pub fn text(input_text: &str, wrap: Option<u32>, text_texture: &Texture2D) -> Vec<SpriteToDraw> {
  let wrap = wrap.unwrap_or(u32::MAX);
  input_text
    .char_indices()
    .flat_map(|(char_index, input_char)| {
      let sprite_index = input_char as u32 - 32;

      let sprite_y = sprite_index / 16;
      let sprite_x = sprite_index % 16;
      let adjusted_sprite_y = 13 - sprite_y;
      let adjusted_sprite_index = sprite_x + adjusted_sprite_y * 16;

      draw_from_sprite_sheet(
        adjusted_sprite_index as i32,
        SpriteSheetArgs {
          width: 8,
          height: 8,
          num_columns: 16,
          num_sprites: 224,
          offset: Some(Vec2 {
            x: (char_index as u32 % wrap) as f32 * 8.0,
            y: (char_index as u32 / wrap) as f32 * 8.0,
          }),
          z_position: None,
        },
        text_texture,
      )
    })
    .collect()
}

pub struct SpriteSheetArgs {
  pub num_sprites: i32,
  pub num_columns: i32,
  pub width: i32,
  pub height: i32,
  pub offset: Option<Vec2>,
  pub z_position: Option<f32>,
}
pub fn draw_from_sprite_sheet(
  index: i32,
  args: SpriteSheetArgs,
  texture: &Texture2D,
) -> Vec<SpriteToDraw> {
  let index = index % args.num_sprites;

  let target_column = index % args.num_columns;
  let target_row = index / args.num_columns;

  let x = (target_column * args.width) as f32;
  let y = (target_row * args.height) as f32;

  vec![SpriteToDraw {
    offset: args.offset,
    z_position: args.z_position,
    ..SpriteToDraw::default(
      texture,
      Rect {
        x,
        y,
        w: args.width as f32,
        h: args.height as f32,
      },
    )
  }]
}

pub fn tiled_sprites_to_draw(
  dimensions: &PhysicsVector,
  texture: &Texture2D,
  source_offset: Option<Vec2>,
  z_offset: Option<f32>,
) -> Vec<SpriteToDraw> {
  let texture = &Rc::new(texture.weak_clone());

  let map_dimensions = dimensions.into_vec() * 8.0;

  let num_full_tiles_x = map_dimensions.x as i32 / 8;
  let num_full_tiles_y = map_dimensions.y as i32 / 8;

  let source_offset_x = source_offset
    .map(|source_offset| source_offset.x)
    .unwrap_or(0.0);
  let source_offset_y = source_offset
    .map(|source_offset| source_offset.y)
    .unwrap_or(0.0);

  let construct_sprite = |source: Rect, offset: Vec2| SpriteToDraw {
    offset: Some(offset),
    z_position: z_offset,
    ..SpriteToDraw::default(texture, source)
  };

  let full_tiles = (0..num_full_tiles_x).flat_map(move |x| {
    (0..num_full_tiles_y).map(move |y| {
      construct_sprite(
        Rect {
          x: 8.0 + source_offset_x,
          y: 8.0 + source_offset_y,
          w: 8.0,
          h: 8.0,
        },
        Vec2 {
          x: x as f32 * 8.0 - (map_dimensions.x / 2.0) + 4.0,
          y: y as f32 * 8.0 - (map_dimensions.y / 2.0) + 4.0,
        },
      )
    })
  });

  let partial_tile_x = (map_dimensions.x as i32 % 8) as f32;
  let partial_tile_y = (map_dimensions.y as i32 % 8) as f32;

  let bottom_row = (0..num_full_tiles_x).map(move |x| {
    construct_sprite(
      Rect {
        x: 8.0 + source_offset_x,
        y: 8.0 + source_offset_y,
        w: 8.0,
        h: partial_tile_y,
      },
      Vec2 {
        x: x as f32 * 8.0 - (map_dimensions.x / 2.0) + 4.0,
        y: num_full_tiles_y as f32 * 8.0 - (map_dimensions.y / 2.0) + (partial_tile_y / 2.0),
      },
    )
  });

  let right_column = (0..num_full_tiles_y).map(move |y| {
    construct_sprite(
      Rect {
        x: 8.0 + source_offset_x,
        y: 8.0 + source_offset_y,
        w: partial_tile_x,
        h: 8.0,
      },
      Vec2 {
        x: num_full_tiles_x as f32 * 8.0 - (map_dimensions.x / 2.0) + (partial_tile_x / 2.0),
        y: y as f32 * 8.0 - (map_dimensions.y / 2.0) + 4.0,
      },
    )
  });

  let bottom_right_tile = construct_sprite(
    Rect {
      x: 8.0 + source_offset_x,
      y: 8.0 + source_offset_y,
      w: partial_tile_x,
      h: partial_tile_y,
    },
    Vec2 {
      x: num_full_tiles_x as f32 * 8.0 - (map_dimensions.x / 2.0) + (partial_tile_x / 2.0),
      y: num_full_tiles_y as f32 * 8.0 - (map_dimensions.y / 2.0) + (partial_tile_y / 2.0),
    },
  );

  let left_edge = (0..num_full_tiles_y).map(move |y| {
    construct_sprite(
      Rect {
        x: 0.0 + source_offset_x,
        y: 8.0 + source_offset_y,
        w: 8.0,
        h: 8.0,
      },
      Vec2 {
        x: -(map_dimensions.x / 2.0) - 4.0,
        y: y as f32 * 8.0 - (map_dimensions.y / 2.0) + 4.0,
      },
    )
  });

  let right_edge = (0..num_full_tiles_y).map(move |y| {
    construct_sprite(
      Rect {
        x: 16.0 + source_offset_x,
        y: 8.0 + source_offset_y,
        w: 8.0,
        h: 8.0,
      },
      Vec2 {
        x: (map_dimensions.x / 2.0) + 4.0,
        y: y as f32 * 8.0 - (map_dimensions.y / 2.0) + 4.0,
      },
    )
  });

  let left_edge_remainder = construct_sprite(
    Rect {
      x: 0.0 + source_offset_x,
      y: 8.0 + source_offset_y,
      w: 8.0,
      h: partial_tile_y,
    },
    Vec2 {
      x: -(map_dimensions.x / 2.0) - 4.0,
      y: num_full_tiles_y as f32 * 8.0 - (map_dimensions.y / 2.0) + (partial_tile_y / 2.0),
    },
  );

  let right_edge_remainder = construct_sprite(
    Rect {
      x: 16.0 + source_offset_x,
      y: 8.0 + source_offset_y,
      w: 8.0,
      h: partial_tile_y,
    },
    Vec2 {
      x: (map_dimensions.x / 2.0) + 4.0,
      y: num_full_tiles_y as f32 * 8.0 - (map_dimensions.y / 2.0) + (partial_tile_y / 2.0),
    },
  );

  let top_edge = (0..num_full_tiles_x).map(move |x| {
    construct_sprite(
      Rect {
        x: 8.0 + source_offset_x,
        y: 0.0 + source_offset_y,
        w: 8.0,
        h: 8.0,
      },
      Vec2 {
        x: x as f32 * 8.0 - (map_dimensions.x / 2.0) + 4.0,
        y: -(map_dimensions.y / 2.0) - 4.0,
      },
    )
  });

  let bottom_edge = (0..num_full_tiles_x).map(move |x| {
    construct_sprite(
      Rect {
        x: 8.0 + source_offset_x,
        y: 16.0 + source_offset_y,
        w: 8.0,
        h: 8.0,
      },
      Vec2 {
        x: x as f32 * 8.0 - (map_dimensions.x / 2.0) + 4.0,
        y: (map_dimensions.y / 2.0) + 4.0,
      },
    )
  });

  let top_edge_remainder = construct_sprite(
    Rect {
      x: 8.0 + source_offset_x,
      y: 0.0 + source_offset_y,
      w: partial_tile_x,
      h: 8.0,
    },
    Vec2 {
      x: num_full_tiles_x as f32 * 8.0 - (map_dimensions.x / 2.0) + (partial_tile_x / 2.0),
      y: -(map_dimensions.y / 2.0) - 4.0,
    },
  );

  let bottom_edge_remainder = construct_sprite(
    Rect {
      x: 8.0 + source_offset_x,
      y: 16.0 + source_offset_y,
      w: partial_tile_x,
      h: 8.0,
    },
    Vec2 {
      x: num_full_tiles_x as f32 * 8.0 - (map_dimensions.x / 2.0) + (partial_tile_x / 2.0),
      y: (map_dimensions.y / 2.0) + 4.0,
    },
  );

  let top_left_corner = construct_sprite(
    Rect {
      x: 0.0 + source_offset_x,
      y: 0.0 + source_offset_y,
      w: 8.0,
      h: 8.0,
    },
    Vec2 {
      x: -(map_dimensions.x / 2.0) - 4.0,
      y: -(map_dimensions.y / 2.0) - 4.0,
    },
  );

  let bottom_right_corner = construct_sprite(
    Rect {
      x: 16.0 + source_offset_x,
      y: 16.0 + source_offset_y,
      w: 8.0,
      h: 8.0,
    },
    Vec2 {
      x: num_full_tiles_x as f32 * 8.0 - (map_dimensions.x / 2.0) + (partial_tile_x) + 4.0,
      y: num_full_tiles_y as f32 * 8.0 - (map_dimensions.y / 2.0) + (partial_tile_y) + 4.0,
    },
  );

  let top_right_corner = construct_sprite(
    Rect {
      x: 16.0 + source_offset_x,
      y: 0.0 + source_offset_y,
      w: 8.0,
      h: 8.0,
    },
    Vec2 {
      x: num_full_tiles_x as f32 * 8.0 - (map_dimensions.x / 2.0) + (partial_tile_x) + 4.0,
      y: -(map_dimensions.y / 2.0) - 4.0,
    },
  );

  let bottom_left_corner = construct_sprite(
    Rect {
      x: 0.0 + source_offset_x,
      y: 16.0 + source_offset_y,
      w: 8.0,
      h: 8.0,
    },
    Vec2 {
      x: -(map_dimensions.x / 2.0) - 4.0,
      y: num_full_tiles_y as f32 * 8.0 - (map_dimensions.y / 2.0) + (partial_tile_y) + 4.0,
    },
  );

  full_tiles
    .chain(bottom_row)
    .chain(right_column)
    .chain([bottom_right_tile])
    .chain(left_edge)
    .chain(right_edge)
    .chain([left_edge_remainder])
    .chain([right_edge_remainder])
    .chain(top_edge)
    .chain(bottom_edge)
    .chain([top_edge_remainder])
    .chain([bottom_edge_remainder])
    .chain([top_left_corner])
    .chain([bottom_right_corner])
    .chain([top_right_corner])
    .chain([bottom_left_corner])
    .collect()
}
